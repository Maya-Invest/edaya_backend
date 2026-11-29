import type { AttendanceOccurrence, AttendanceSheet, CommandJson, TeacherWorkflowState } from '@edaya/core'
import type { z } from 'zod'
/* eslint-disable dot-notation -- TypeScript requires bracket access for command-owned payload index signatures. */
import type { BaseSchoolService } from '../../services/base-school-service'
import type { SchoolCommandKey } from '../../services/runtime/school-command-catalog'
import type { AttendanceWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
import { attendanceArrivalSchema, attendanceCallCommandSchema, attendanceCallQuerySchema, attendanceCallSchema, AttendanceJustificationStatus, AttendanceRecord, AttendanceSheetKind, AttendanceSheetStatus, AttendanceStatus, BusinessRuleViolationError, correctAttendanceMarkSchema, dailyAttendanceStatusInput } from '@edaya/core'
import { schoolCommandScope } from '../../services/commands/school-command-scope'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { academicStateLock } from '../academics/marks-state'
import { ATTENDANCE_RECORDED_EVENT_KEY, runWorkflowNotifications } from '../notifications'
import { schoolBound } from '../shared/school-bound'
import { loadParticipation, placementEffectiveAt, subjectRoster } from '../subject-enrollment/participation'
import { correctAttendanceMark } from './marks'
import { occurrenceOfSheet, resolveAttendanceOccurrence, startSheet } from './occurrence'
import { legacyAnchorSheetId } from './sheets'

function fail(code: string, message: string): never {
  throw new BusinessRuleViolationError(code, message)
}

type CallInput = z.infer<typeof attendanceCallCommandSchema>
type MarkTimeInput = z.infer<typeof attendanceArrivalSchema>

export interface ReviewAttendanceJustificationInput {
  assessmentId?: string
  notes?: string | null
  studentId: string
  attendanceId?: string
  lessonSessionId?: string
  decision?: AttendanceJustificationStatus
  reason?: string
}

export interface RequestAttendanceJustificationInput {
  studentId: string
  attendanceId: string
  reason: string
}

/** The pre-sheet response of the teacher call commands, kept until clients read sheets. */
function legacyCallState(sheet: AttendanceSheet): TeacherWorkflowState {
  return { schoolId: sheet.schoolId, workflow: 'attendance', targetId: sheet.id, version: sheet.version, locked: sheet.submitted, payload: { entries: sheet.draftEntries, rosterStudentIds: sheet.rosterStudentIds }, history: sheet.history }
}

/**
 * One attendance call per occurrence, shared by staff and teachers: take the roster, save a draft,
 * submit, then record arrivals and departures. Once submitted, staff with attendance validation
 * correct marks directly and everyone else requests a correction.
 */
export class AttendanceWorkflow {
  private readonly repositories: AttendanceWorkflowRepositories

  constructor(private readonly base: BaseSchoolService) {
    this.repositories = pickWorkflowRepositories('attendance', base.repositories)
  }

  private get actor() { return this.base.actor }

  private human() {
    if (this.actor.kind !== 'teacher' && this.actor.kind !== 'staff')
      denyResourceAccess()
    return this.actor
  }

  private async run<T>(command: SchoolCommandKey, input: { requestId: string }, authorize: () => Promise<unknown>, execute: () => Promise<T>) {
    this.human()
    return this.base.commandExecution.execute({
      scope: await schoolCommandScope(this.actor, command, input.requestId),
      input,
      resultMode: 'ordinary',
      lockKeys: [academicStateLock(this.actor.schoolId)],
      authorize: async () => {
        await authorize()
      },
      execute,
      persistResult: result => JSON.parse(JSON.stringify(result)) as CommandJson,
      replay: async stored => stored as T,
      audit: () => [{ event: command, resourceType: 'attendance', resourceId: input.requestId }],
    })
  }

  private withAcademicState<T>(operation: () => Promise<T>): Promise<T> {
    return this.base.atomicExecution.execute(operation, { lockKeys: [academicStateLock(this.actor.schoolId)] })
  }

  // ---- Call context ----

  /** The call's occurrence and its sheet (existing, or a fresh draft that is not yet saved). */
  private async callContext(occurrence: AttendanceOccurrence) {
    if (occurrence.kind === AttendanceSheetKind.Lesson)
      await this.base.access.teacherCorrections.assertLessonAttendance(occurrence.lessonSessionId)
    const context = await resolveAttendanceOccurrence(this.repositories, this.actor.schoolId, occurrence)
    const existing = await this.repositories.attendanceSheets.findById(context.sheetId)
    const sheet = existing ?? startSheet(context)
    if (occurrence.kind === AttendanceSheetKind.Daily)
      await this.base.access.entity('attendanceSheets').assertSave(sheet, existing)
    return { ...context, sheet, existing }
  }

  private async roster(classGroupId: string, at: Date, classSubjectId?: string) {
    if (classSubjectId)
      return subjectRoster(await loadParticipation(this.repositories, [classGroupId]), classSubjectId, at)
    return (await this.repositories.enrollments.list({ classGroupId })).filter(e => placementEffectiveAt(e, at)).map(e => e.studentId)
  }

  /** Correction and timing state of one mark (version, explanation, arrival and departure history). */
  private markState(recordId: string) {
    return this.repositories.teacherCorrections.state(this.actor.schoolId, 'attendance', recordId)
  }

  private async rememberMark(recordId: string, action: string, payload: Record<string, unknown>) {
    const previous = await this.markState(recordId)
    const legacyOriginal = previous?.payload['legacyOriginal']
    if (legacyOriginal !== undefined)
      payload = { ...payload, legacyOriginal }
    const state: TeacherWorkflowState = { schoolId: this.actor.schoolId, workflow: 'attendance', targetId: recordId, version: (previous?.version ?? 0) + 1, locked: true, payload, history: [...previous?.history ?? [], { at: new Date().toISOString(), subjectId: this.human().subjectId, action, payload }] }
    await this.repositories.teacherCorrections.saveState(state)
    return state
  }

  private async requireMark(recordId: string) {
    const record = await schoolBound(this.repositories.attendance, this.actor.schoolId).findById(recordId)
    if (!record)
      denyResourceAccess()
    return record
  }

  /** The live window of the call a mark belongs to. */
  private async recordWindow(record: AttendanceRecord) {
    const sheet = await this.repositories.attendanceSheets.findById(record.sheetId)
    return sheet && sheet.schoolId === this.actor.schoolId ? occurrenceOfSheet(this.repositories, sheet) : undefined
  }

  // ---- Queries ----

  /** The call as the register screen shows it: roster, draft or official marks, and per-mark state. */
  async getCall(raw: z.input<typeof attendanceCallQuerySchema>) {
    const { occurrence } = attendanceCallQuerySchema.parse(raw)
    const context = await this.callContext(occurrence as AttendanceOccurrence)
    const sheet = context.existing
    const records = await this.repositories.attendance.list({ sheetId: context.sheetId })
    const submitted = sheet?.submitted ?? records.length > 0
    const savedEntries = sheet?.draftEntries ?? []
    const frozenRoster = sheet?.rosterStudentIds ?? []
    const roster = submitted ? [...new Set([...frozenRoster, ...records.map(r => r.studentId)])] : [...new Set([...(await this.roster(context.classGroupId, context.startsAt, context.classSubjectId)), ...savedEntries.map(row => row.studentId)])]
    const students = await this.repositories.students.findByIds(roster)
    const official = await Promise.all(records.map(async (record) => {
      const recordState = await this.markState(record.id)
      const pending = (await this.repositories.teacherCorrections.forTarget(this.actor.schoolId, 'attendance', record.id)).find(c => c.status === 'pending' && c.authorSubjectId === this.human().subjectId)
      const departedAt = recordState?.history.find(event => event.action === 'departure')?.payload['departedAt'] ?? null
      return { ...record.data, departedAt, workflowVersion: recordState?.version ?? 0, pendingCorrection: pending, teacherExplanation: recordState?.payload['teacherExplanation'] ?? null }
    }))
    return { key: context.sheetId, version: sheet?.version ?? 0, submitted, entries: submitted ? official.map(r => ({ studentId: r.studentId, status: r.status, notes: r.notes, teacherExplanation: r.teacherExplanation })) : savedEntries, records: official, students: students.map(s => ({ id: s.id, firstName: s.firstName, lastName: s.lastName })) }
  }

  /** @deprecated Use {@link getCall}; kept for clients that still send `anchor`. */
  getLegacyCall(input: { anchor: z.input<typeof attendanceCallSchema>['anchor'] }) {
    return this.getCall({ occurrence: input.anchor })
  }

  /** @deprecated Teacher-only daily status; `getCall` returns `submitted` for any occurrence. */
  async getDailyStatus(raw: z.input<typeof dailyAttendanceStatusInput>) {
    if (this.actor.kind !== 'teacher')
      denyResourceAccess()
    const input = dailyAttendanceStatusInput.parse(raw)
    return this.base.atomicExecution.execute(async () => {
      const { existing } = await this.callContext({ kind: AttendanceSheetKind.Daily, classGroupId: input.classGroupId, date: new Date(input.date) })
      return { submitted: existing?.submitted ?? false }
    }, { readSnapshot: true })
  }

  // ---- Call commands ----

  /** Saves a draft of the call, or submits it once every pupil on the roster has a mark. */
  saveDraft(raw: z.input<typeof attendanceCallCommandSchema>) {
    const input = attendanceCallCommandSchema.parse(raw)
    return this.call('saveAttendanceDraft', 'save', input, sheet => sheet.data)
  }

  submit(raw: z.input<typeof attendanceCallCommandSchema>) {
    const input = attendanceCallCommandSchema.parse(raw)
    return this.call('submitAttendance', 'submit', input, sheet => sheet.data)
  }

  /** @deprecated `saveTeacherAttendanceDraft` / `submitTeacherAttendance`: same call, legacy input and response. */
  legacyCall(action: 'save' | 'submit', raw: z.input<typeof attendanceCallSchema>) {
    const { anchor, ...rest } = attendanceCallSchema.parse(raw)
    return this.call(action === 'save' ? 'saveTeacherAttendanceDraft' : 'submitTeacherAttendance', action, { ...rest, occurrence: anchor }, legacyCallState)
  }

  private call<T>(command: SchoolCommandKey, action: 'save' | 'submit', input: CallInput, present: (sheet: AttendanceSheet) => T) {
    const occurrence = input.occurrence as AttendanceOccurrence
    return this.run(command, input, () => this.callContext(occurrence), async () => {
      const context = await this.callContext(occurrence)
      const sheet = context.existing
      const existing = await this.repositories.attendance.findOne({ sheetId: context.sheetId })
      if (sheet?.submitted || existing)
        fail('CORRECTION_REQUIRED', 'Attendance has been submitted; request a correction or record an arrival')
      if ((sheet?.version ?? 0) !== input.expectedVersion)
        fail('ATTENDANCE_VERSION_CONFLICT', 'The attendance call changed; synchronize before submitting')
      const prior = sheet?.draftEntries ?? []
      const roster = [...new Set([...(await this.roster(context.classGroupId, context.startsAt, context.classSubjectId)), ...prior.map(entry => entry.studentId)])]
      if (new Set(input.entries.map(e => e.studentId)).size !== input.entries.length)
        fail('DUPLICATE_ATTENDANCE', 'Each student may appear only once')
      if (input.entries.some(e => !roster.includes(e.studentId)))
        denyResourceAccess()
      const entries = [...new Map([...prior, ...input.entries].map(e => [e.studentId, e])).values()].filter(e => roster.includes(e.studentId))
      const submit = action === 'submit'
      if (submit && (!roster.length || roster.some(id => !entries.some(e => e.studentId === id))))
        fail('ATTENDANCE_INCOMPLETE', 'Record every student before finishing attendance')
      const at = new Date()
      const actor = this.human()
      const next = context.sheet.copyWith({
        version: (sheet?.version ?? 0) + 1,
        draftEntries: entries,
        rosterStudentIds: roster,
        history: [...context.sheet.history, { at: at.toISOString(), subjectId: actor.subjectId, action: submit ? 'submitted' : 'draft_saved', payload: { entries, rosterStudentIds: roster } }],
        ...(submit ? { status: AttendanceSheetStatus.Submitted, submittedAt: at, submittedBy: actor.actorId } : {}),
        updatedAt: at,
      })
      await this.repositories.attendanceSheets.save(next)
      if (submit) {
        const records = entries.map(entry => new AttendanceRecord({ id: crypto.randomUUID(), schoolId: next.schoolId, sheetId: next.id, studentId: entry.studentId, status: entry.status as AttendanceStatus, notes: entry.notes ?? undefined, createdBy: actor.actorId }))
        await this.repositories.attendance.batchSave(records)
        for (const [index, record] of records.entries()) await this.rememberMark(record.id, 'initial_submission', { original: record.data, teacherExplanation: entries[index]?.teacherExplanation ?? null })
        await runWorkflowNotifications(this.base, ATTENDANCE_RECORDED_EVENT_KEY, { records, schoolId: this.actor.schoolId })
      }
      return present(next)
    })
  }

  // ---- Arrivals and departures ----

  /** Turns a recorded absence into a late arrival while the call is live. */
  recordArrival(raw: z.input<typeof attendanceArrivalSchema>) {
    return this.arrival('recordAttendanceArrival', attendanceArrivalSchema.parse(raw), ({ record }) => ({ version: record.version, record: record.mark }))
  }

  /** @deprecated `recordTeacherAttendanceArrival`: same arrival, legacy response. */
  legacyArrival(raw: z.input<typeof attendanceArrivalSchema>) {
    return this.arrival('recordTeacherAttendanceArrival', attendanceArrivalSchema.parse(raw), ({ state }) => state)
  }

  private arrival<T>(command: SchoolCommandKey, input: MarkTimeInput, present: (result: { state: TeacherWorkflowState, record: { version: number, mark: AttendanceRecord['data'] } }) => T) {
    return this.run(command, input, () => this.base.access.teacherCorrections.assertAttendanceRecord(input.recordId), async () => {
      const record = await this.requireMark(input.recordId)
      const state = await this.markState(record.id)
      if ((state?.version ?? 0) !== input.expectedVersion)
        fail('ATTENDANCE_VERSION_CONFLICT', 'The attendance record changed')
      const occurrence = await this.recordWindow(record)
      const now = new Date()
      if (!occurrence || input.occurredAt < occurrence.startsAt || input.occurredAt > occurrence.endsAt || now > occurrence.endsAt || input.occurredAt > now)
        fail('ATTENDANCE_ARRIVAL_REVIEW_REQUIRED', 'This arrival is outside the active attendance window; request a correction')
      if (record.status !== AttendanceStatus.Absent)
        fail('ATTENDANCE_ARRIVAL_NOT_APPLICABLE', 'An arrival can be appended only to a recorded absence')
      const updated = new AttendanceRecord({ ...record.data, status: AttendanceStatus.Late, updatedAt: now })
      await this.repositories.attendance.save(updated)
      await runWorkflowNotifications(this.base, ATTENDANCE_RECORDED_EVENT_KEY, { records: [updated], schoolId: this.actor.schoolId, correction: true })
      const saved = await this.rememberMark(record.id, 'arrival', { ...state?.payload, occurredAt: input.occurredAt.toISOString(), previous: record.data })
      return present({ state: saved, record: { version: saved.version, mark: updated.data } })
    })
  }

  /** Records when a present or late pupil left, once per mark, during the call. */
  recordDeparture(raw: z.input<typeof attendanceArrivalSchema>, command: SchoolCommandKey = 'recordAttendanceDeparture') {
    const input = attendanceArrivalSchema.parse(raw)
    return this.run(command, input, () => this.base.access.teacherCorrections.assertAttendanceRecord(input.recordId), async () => {
      const record = await this.requireMark(input.recordId)
      const state = await this.markState(record.id)
      if ((state?.version ?? 0) !== input.expectedVersion)
        fail('ATTENDANCE_VERSION_CONFLICT', 'The attendance record changed')
      if (record.status === AttendanceStatus.Absent || state?.history.some(event => event.action === 'departure'))
        fail('ATTENDANCE_DEPARTURE_NOT_APPLICABLE', 'Record one departure for a pupil who is present or late')
      const occurrence = await this.recordWindow(record)
      const now = new Date()
      const arrival = state?.history.slice().reverse().find(event => event.action === 'arrival')?.payload['occurredAt']
      if (!occurrence || input.occurredAt < occurrence.startsAt || now > occurrence.endsAt || input.occurredAt > now || (typeof arrival === 'string' && input.occurredAt < new Date(arrival)))
        fail('ATTENDANCE_DEPARTURE_OUTSIDE_WINDOW', 'Record the departure during this register, after arrival')
      const departedAt = input.occurredAt.toISOString()
      const saved = await this.rememberMark(record.id, 'departure', { ...state?.payload, departedAt })
      return { version: saved.version, departedAt }
    })
  }

  // ---- Staff corrections and justifications ----

  /**
   * Staff who validate attendance for the class correct a submitted mark directly. A pending
   * correction request must be decided first, so the reviewer never approves a stale proposal.
   */
  correctMark(raw: z.input<typeof correctAttendanceMarkSchema>) {
    const input = correctAttendanceMarkSchema.parse(raw)
    return this.run('correctAttendanceMark', input, async () => {
      if (this.human().kind !== 'staff')
        denyResourceAccess()
      const record = await this.requireMark(input.recordId)
      const sheet = await this.repositories.attendanceSheets.findById(record.sheetId)
      if (!sheet)
        denyResourceAccess()
      await this.base.access.teacherCorrections.assertReview('attendance', sheet.classGroupId)
    }, async () => {
      const record = await this.requireMark(input.recordId)
      const state = await this.markState(record.id)
      if ((state?.version ?? 0) !== input.expectedVersion)
        fail('ATTENDANCE_VERSION_CONFLICT', 'The attendance record changed')
      if ((await this.repositories.teacherCorrections.forTarget(this.actor.schoolId, 'attendance', record.id)).some(row => row.status === 'pending'))
        fail('CORRECTION_PENDING', 'Approve or reject the pending correction request first')
      const notes = input.notes === undefined ? record.notes ?? null : input.notes
      if (record.status === input.status && (record.notes ?? null) === notes)
        fail('CORRECTION_UNCHANGED', 'The proposed values are unchanged')
      const corrected = await correctAttendanceMark(this.base, this.repositories, record, { status: input.status as AttendanceStatus, notes }, this.human().actorId)
      const saved = await this.rememberMark(record.id, 'staff_corrected', { ...state?.payload, before: record.data, reason: input.reason ?? null })
      return { version: saved.version, record: corrected.data }
    })
  }

  async reviewJustification({ studentId, attendanceId, lessonSessionId, assessmentId, decision, reason, notes }: ReviewAttendanceJustificationInput): Promise<AttendanceRecord> {
    return this.withAcademicState(async () => {
      const supplied = [attendanceId, lessonSessionId, assessmentId].filter(Boolean)
      const sheetId = supplied.length === 1 ? legacyAnchorSheetId({ attendanceId, lessonSessionId, assessmentId }) : undefined
      if (!sheetId)
        fail('ATTENDANCE_ANCHOR_REQUIRED', 'Select exactly one lesson or daily attendance call')
      const existing = await this.repositories.attendance.findOne({ studentId, sheetId })
      if (!existing)
        denyResourceAccess()
      const record = existing.copyWith({
        justificationStatus: decision ?? AttendanceJustificationStatus.Excused,
        reason,
        notes: notes === undefined ? existing.notes : notes,
        updatedAt: new Date(),
        justifiedAt: new Date(),
        justifiedByStaffId: resolveAuditActorId(this.actor),
      })
      await this.base.entities.attendance.save(record)
      return record
    })
  }

  async requestJustification({ studentId, attendanceId, reason }: RequestAttendanceJustificationInput): Promise<AttendanceRecord> {
    return this.withAcademicState(async () => {
      const existing = await this.repositories.attendance.findById(attendanceId)
      if (!existing || existing.studentId !== studentId)
        denyResourceAccess()
      const record = existing.copyWith({ justificationStatus: AttendanceJustificationStatus.Pending, reason })
      await this.base.entities.attendance.save(record)
      return record
    })
  }
}
