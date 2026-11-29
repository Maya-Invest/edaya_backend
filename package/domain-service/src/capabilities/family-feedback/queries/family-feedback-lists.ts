import type {
  FamilyFeedbackCampaign,
  FamilyFeedbackSlot,
  StaffFeedbackOptionScopes,
  StaffFeedbackOptionsInput,
  TeacherFeedbackSelection,
} from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import { AuthorizationError, denyResourceAccess } from '@edaya/authorization'
import {
  FamilyFeedbackCampaignStatus,
  familyFeedbackSnapshotId,
  StudentClassEnrollmentStatus,
} from '@edaya/core'
import { formatPersonName } from '../../notifications/templates/format-notification-variables'
import { groupByKey, loadInBatches } from '../../shared/bounded-reads'
import { repositoriesOf } from '../../shared/repositories'
import { assertFamilyFeedbackManage, assertFamilyFeedbackRead } from '../access'

export type FamilyFeedbackSlotState = 'open' | 'completed' | 'already_completed' | 'closed' | 'revoked'

export function feedbackSlotState(
  campaign: FamilyFeedbackCampaign,
  slot: FamilyFeedbackSlot,
  guardianId: string,
  eligible: boolean,
): FamilyFeedbackSlotState {
  if (slot.isCompleted)
    return slot.completingGuardianId === guardianId ? 'completed' : 'already_completed'
  if (!eligible)
    return 'revoked'
  return campaign.status === FamilyFeedbackCampaignStatus.Open ? 'open' : 'closed'
}

export interface GuardianFeedbackTargetItem {
  targetId: string
  studentId: string
  studentName: string
  teacherName: string
  subjectName: string
  className: string
  slotId: string
  slotState: FamilyFeedbackSlotState
  completedAt?: string
}

export interface GuardianFeedbackCampaignItem {
  campaignId: string
  title: string
  status: FamilyFeedbackCampaignStatus
  closesAt?: string
  allowComment: boolean
  totalTargets: number
  completedTargets: number
  pendingTargets: number
  targets: GuardianFeedbackTargetItem[]
}

export async function readGuardianFeedbackCampaigns(
  base: BaseSchoolService,
  studentId?: string,
): Promise<GuardianFeedbackCampaignItem[]> {
  const repositories = repositoriesOf(base, ['enrollments', 'familyFeedbackCampaigns', 'familyFeedbackSlots', 'familyFeedbackTargets'])
  const actor = base.actor
  if (actor.kind !== 'guardian')
    denyResourceAccess()
  return base.atomicExecution.execute(async () => {
    const access = base.access.forOperation()
    const links = await base.entities.guardianLinks.list({
      guardianId: actor.guardianId,
      ...(studentId ? { studentId } : {}),
    }, access)
    const pupilIds = links.filter(link => link.schoolId === actor.schoolId).map(link => link.studentId)
    if (studentId && !pupilIds.length)
      denyResourceAccess()
    if (!pupilIds.length)
      return []
    const repo = repositories
    const slots = await loadInBatches(
      pupilIds,
      ids => repo.familyFeedbackSlots.forSchool!(actor.schoolId).list({ studentId: { $in: ids } }),
    )
    if (!slots.length)
      return []
    const campaigns = await loadInBatches(
      slots.map(slot => slot.campaignId),
      ids => repo.familyFeedbackCampaigns.forSchool!(actor.schoolId).findByIds(ids),
    )
    const visible = campaigns.filter(
      row => row.status !== FamilyFeedbackCampaignStatus.Draft && row.status !== FamilyFeedbackCampaignStatus.Scheduled,
    )
    if (!visible.length)
      return []
    const visibleIds = new Set(visible.map(row => row.id))
    const visibleSlots = slots.filter(slot => visibleIds.has(slot.campaignId))

    const [guardian, students, placements, targets] = await Promise.all([
      base.entities.guardians.findById(actor.guardianId, access),
      loadInBatches(pupilIds, ids => base.entities.students.list({ id: { $in: ids } }, access)),
      loadInBatches(pupilIds, ids => repo.enrollments.forSchool!(actor.schoolId).list({
        studentId: { $in: ids },
        status: StudentClassEnrollmentStatus.Active,
      })),
      loadInBatches(
        visibleSlots.map(slot => slot.targetId),
        ids => repo.familyFeedbackTargets.forSchool!(actor.schoolId).findByIds(ids),
      ),
    ])
    if (!guardian?.hasAccess || guardian.schoolId !== actor.schoolId)
      denyResourceAccess()

    const activePlacements = new Set(placements.map(row => JSON.stringify([row.studentId, row.classGroupId, row.academicYearId])))
    const byStudent = new Map(students.filter(row => row.schoolId === actor.schoolId).map(row => [row.id, row]))
    const byTarget = new Map(targets.filter(row => row.schoolId === actor.schoolId).map(row => [row.id, row]))
    const slotsByCampaign = groupByKey(visibleSlots, row => row.campaignId)

    const sortedCampaigns = [...visible].sort((a, b) => {
      if (a.status === FamilyFeedbackCampaignStatus.Open && b.status !== FamilyFeedbackCampaignStatus.Open)
        return -1
      if (b.status === FamilyFeedbackCampaignStatus.Open && a.status !== FamilyFeedbackCampaignStatus.Open)
        return 1
      return b.createdAt.getTime() - a.createdAt.getTime()
    })

    const result: GuardianFeedbackCampaignItem[] = []
    for (const campaign of sortedCampaigns) {
      const campaignSlots = slotsByCampaign.get(campaign.id) ?? []
      const targetItems: GuardianFeedbackTargetItem[] = []
      for (const slot of campaignSlots) {
        const student = byStudent.get(slot.studentId)
        const target = byTarget.get(slot.targetId)
        if (!student || !target)
          continue
        const eligible = activePlacements.has(JSON.stringify([slot.studentId, target.classGroupId, campaign.academicYearId]))
        targetItems.push({
          targetId: target.id,
          studentId: student.id,
          studentName: formatPersonName(student.firstName, student.lastName),
          teacherName: target.teacherNameSnapshot,
          subjectName: target.subjectNameSnapshot,
          className: target.classNameSnapshot,
          slotId: slot.id,
          slotState: feedbackSlotState(campaign, slot, guardian.id, eligible),
          completedAt: slot.completedAt?.toISOString(),
        })
      }
      if (!targetItems.length)
        continue
      targetItems.sort((a, b) =>
        a.studentName.localeCompare(b.studentName)
        || a.subjectName.localeCompare(b.subjectName)
        || a.teacherName.localeCompare(b.teacherName),
      )
      const completedTargets = targetItems.filter(item => item.slotState === 'completed' || item.slotState === 'already_completed').length
      const pendingTargets = targetItems.filter(item => item.slotState === 'open').length
      result.push({
        campaignId: campaign.id,
        title: campaign.title,
        status: campaign.status,
        closesAt: campaign.closesAt?.toISOString(),
        allowComment: campaign.templateSnapshot?.allowComment ?? false,
        totalTargets: targetItems.length,
        completedTargets,
        pendingTargets,
        targets: targetItems,
      })
    }
    return result
  }, { readSnapshot: true })
}

export async function readTeacherFeedbackResults(base: BaseSchoolService, input: { academicYearId?: string } = {}) {
  const repositories = repositoriesOf(base, ['familyFeedbackCampaigns', 'familyFeedbackSnapshots', 'familyFeedbackTargets'])
  const actor = base.actor
  if (actor.kind !== 'teacher')
    denyResourceAccess()
  return base.atomicExecution.execute(async () => {
    const repo = repositories
    const targets = await repo.familyFeedbackTargets.forSchool!(actor.schoolId).list({
      teacherId: actor.teacherId,
    })
    if (!targets.length)
      return []
    const [campaigns, snapshots] = await Promise.all([
      loadInBatches(
        targets.map(target => target.campaignId),
        ids => repo.familyFeedbackCampaigns.forSchool!(actor.schoolId).findByIds(ids),
      ),
      loadInBatches(
        targets.map(target => familyFeedbackSnapshotId(target.id)),
        ids => repo.familyFeedbackSnapshots.forSchool!(actor.schoolId).findByIds(ids),
      ),
    ])
    const publishedCampaigns = new Map(
      campaigns
        .filter(c =>
          c.status === FamilyFeedbackCampaignStatus.Published
          && (!input.academicYearId || c.academicYearId === input.academicYearId),
        )
        .map(c => [c.id, c]),
    )
    const snapshotByTarget = new Map(snapshots.map(snap => [snap.targetId, snap]))
    return targets
      .flatMap((target) => {
        const campaign = publishedCampaigns.get(target.campaignId)
        const snapshot = snapshotByTarget.get(target.id)
        if (!campaign || !snapshot)
          return []
        return [{
          ...snapshot.payload,
          targetId: target.id,
          campaignId: campaign.id,
          campaignTitle: campaign.title,
          academicYearId: campaign.academicYearId,
          academicPeriodId: campaign.academicPeriodId,
          classGroupId: target.classGroupId,
          classSubjectId: target.classSubjectId,
          className: target.classNameSnapshot,
          subjectName: target.subjectNameSnapshot,
          publishedAt: snapshot.publishedAt.toISOString(),
        }]
      })
      .sort((a, b) => b.publishedAt.localeCompare(a.publishedAt) || a.targetId.localeCompare(b.targetId))
  }, { readSnapshot: true })
}

export function readTeacherFeedbackSummaries(base: BaseSchoolService, selection: TeacherFeedbackSelection) {
  const repositories = repositoriesOf(base, ['teacherFeedbackSummaries'])
  if (base.actor.kind !== 'teacher')
    denyResourceAccess()
  return repositories.teacherFeedbackSummaries.list(base.actor.schoolId, base.actor.teacherId, selection)
}

export async function readStaffFeedbackTeacherTargets(
  base: BaseSchoolService,
  input: { teacherId: string, academicYearId?: string },
) {
  const repositories = repositoriesOf(base, ['familyFeedbackCampaigns', 'familyFeedbackSlots', 'familyFeedbackSnapshots', 'familyFeedbackTargets'])
  return base.atomicExecution.execute(async () => {
    await assertFamilyFeedbackRead(base)
    const schoolId = base.actor.schoolId
    const repo = repositories
    const targets = await repo.familyFeedbackTargets.forSchool!(schoolId).list({
      teacherId: input.teacherId,
    })
    if (!targets.length)
      return []
    const [campaigns, slots, snapshots] = await Promise.all([
      loadInBatches(
        targets.map(target => target.campaignId),
        ids => repo.familyFeedbackCampaigns.forSchool!(schoolId).findByIds(ids),
      ),
      loadInBatches(
        targets.map(target => target.id),
        ids => repo.familyFeedbackSlots.forSchool!(schoolId).list({ targetId: { $in: ids } }),
      ),
      loadInBatches(
        targets.map(target => familyFeedbackSnapshotId(target.id)),
        ids => repo.familyFeedbackSnapshots.forSchool!(schoolId).findByIds(ids),
      ),
    ])
    const campaignById = new Map(
      campaigns
        .filter(c => !input.academicYearId || c.academicYearId === input.academicYearId)
        .map(c => [c.id, c]),
    )
    const slotsByTarget = groupByKey(slots, s => s.targetId)
    const snapshotByTarget = new Map(snapshots.map(s => [s.targetId, s]))

    return targets
      .flatMap((target) => {
        const campaign = campaignById.get(target.campaignId)
        if (!campaign)
          return []
        const targetSlots = slotsByTarget.get(target.id) ?? []
        const snapshot = snapshotByTarget.get(target.id)
        return [{
          targetId: target.id,
          campaignId: campaign.id,
          campaignTitle: campaign.title,
          campaignStatus: campaign.status,
          academicYearId: campaign.academicYearId,
          academicPeriodId: campaign.academicPeriodId,
          classGroupId: target.classGroupId,
          classSubjectId: target.classSubjectId,
          className: target.classNameSnapshot,
          subjectName: target.subjectNameSnapshot,
          teacherName: target.teacherNameSnapshot,
          eligibleSlotCount: snapshot?.payload.eligibleSlotCount ?? targetSlots.length,
          completedSlotCount: snapshot?.payload.completedSlotCount ?? targetSlots.filter(s => s.isCompleted).length,
          responseRate: snapshot ? snapshot.payload.responseRate : null,
          overallSuppressed: snapshot ? snapshot.payload.overallSuppressed : null,
          themes: snapshot && !snapshot.payload.overallSuppressed ? snapshot.payload.themes : undefined,
          opensAt: campaign.opensAt?.toISOString(),
          closesAt: campaign.closesAt?.toISOString(),
          publishedAt: (snapshot?.publishedAt ?? campaign.publishedAt)?.toISOString(),
        }]
      })
      .sort((a, b) => (b.publishedAt ?? b.closesAt ?? '').localeCompare(a.publishedAt ?? a.closesAt ?? '') || a.targetId.localeCompare(b.targetId))
  }, { readSnapshot: true })
}

export async function feedbackLabelScopes(base: BaseSchoolService, resources: (keyof StaffFeedbackOptionScopes)[]) {
  const access = base.access.forOperation()
  const entries = await Promise.all(resources.map(async (key) => {
    try {
      return [key, await access.entity(key).readScope()] as const
    }
    catch (error) {
      if (!(error instanceof AuthorizationError))
        throw error
      return [key, undefined] as const
    }
  }))
  return Object.fromEntries(entries) as StaffFeedbackOptionScopes
}

export async function readStaffFeedbackOptions(base: BaseSchoolService, input: StaffFeedbackOptionsInput) {
  const repositories = repositoriesOf(base, ['staffFeedbackOptions'])
  return base.atomicExecution.execute(async () => {
    await assertFamilyFeedbackManage(base)
    const scopes = await feedbackLabelScopes(base, ['classGroups'])
    return repositories.staffFeedbackOptions.page(base.actor.schoolId, input, scopes)
  }, { readSnapshot: true })
}
