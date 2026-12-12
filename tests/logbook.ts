import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { entry, chapters, validation } from './logbook-data'
type Client = ReturnType<typeof createSchoolClient>
const group = { classGroupId: 'a', classSubjectId: 'literature-a' }
function normalize(value: any) {
  return JSON.parse(
    JSON.stringify(value, (k, v) => {
      if (k === 'classSubjectProgressRaw')
        return [...v].sort((a, b) =>
          a.classSubjectMatterId.localeCompare(b.classSubjectMatterId),
        )
      if (['recordedAt', 'updatedAt', 'createdAt', 'at'].includes(k))
        return 'timestamp'
      if (k === 'subjectId' && v !== 'literature') return 'account'
      if (k === 'id' && typeof v === 'string' && v.length === 36)
        return 'entry-id'
      return v
    }),
  )
}
export async function chaptersSetup(
  staff: Client,
  teacher: Client,
  expected: any,
) {
  await assert.rejects(teacher.commands.configureSubjectMatter(chapters[0]), {
    status: 403,
  })
  const made = []
  for (const ch of chapters)
    made.push(await staff.commands.configureSubjectMatter(ch))
  assert.deepEqual(normalize(made), normalize(expected.chapterRows))
  assert.deepEqual(
    await staff.queries.getClassSubjectLabels({
      classSubjectIds: [group.classSubjectId],
    }),
    { items: [{ id: 'literature-a', classId: 'a', name: 'Literature' }] },
  )
  for (const id of ['test-deletion', 'test-batch']) {
    await staff.commands.configureSubjectMatter({
      ...chapters[0],
      id,
      sequenceOrder: 3,
    })
    const link = 'csm-literature-a-' + id
    if (id === 'test-deletion')
      await staff.entities.classSubjectMatters.delete({ id: link })
    else await staff.entities.classSubjectMatters.batchDelete({ ids: [link] })
    await staff.commands.removeSubjectMatter({ subjectMatterId: id })
  }
}
export async function logbookChecks(
  staff: Client,
  teacher: Client,
  expected: any,
) {
  const { commands, queries } = teacher
  const save = async (patch: Partial<typeof entry>) =>
    commands.saveTeacherLogbook({ ...entry, ...patch })
  assert.deepEqual(normalize(await save({})), normalize(expected.saved))
  await assert.rejects(save({ requestId: 'stale' }), {
    code: 'CORRECTION_SOURCE_CHANGED',
  })
  await assert.rejects(save({ expectedVersion: 1 }), {
    code: 'COMMAND_REPLAY_CONFLICT',
  })
  const first = entry.proposal.progress[0]
  await assert.rejects(
    save({
      expectedVersion: 1,
      requestId: 'duplicate',
      proposal: { ...entry.proposal, progress: [first, first] },
    }),
    { code: 'DUPLICATE_PROGRESS' },
  )
  await assert.rejects(
    save({
      expectedVersion: 1,
      requestId: 'forged',
      proposal: {
        ...entry.proposal,
        progress: [{ ...first, matterId: 'other' }],
      },
    }),
    { status: 403 },
  )
  await assert.rejects(commands.validateTeacherLogbook(validation), {
    status: 403,
  })
  const validated = await staff.commands.validateTeacherLogbook(validation)
  assert.deepEqual(normalize(validated), normalize(expected.validated))
  assert.deepEqual(
    await staff.commands.validateTeacherLogbook({
      ...validation,
      requestId: 'again',
      lessonSessionIds: ['workshop', 'workshop'],
    }),
    validated,
  )
  assert.deepEqual(normalize(await save({})), normalize(expected.saved))
  await assert.rejects(save({ expectedVersion: 2, requestId: 'locked' }), {
    code: 'CORRECTION_REQUIRED',
  })
  const eligibility = await queries.getTeacherWorkflowState({
    proposal: entry.proposal,
  })
  assert.deepEqual(normalize(eligibility), normalize(expected.eligibility))
  await assert.rejects(
    staff.commands.removeSubjectMatter({ subjectMatterId: 'ch-one' }),
    { code: 'CLASS_SUBJECT_MATTER_HAS_PROGRESS' },
  )
  const book = await staff.queries.getClassLogbook(group)
  assert.deepEqual(normalize(book), normalize(expected.book))
  assert.equal(
    new Set(book.classSubjectProgressRaw.map((row) => row.id)).size,
    2,
  )
  console.log(
    'PASS teacher logbook replay, validation, version conflicts and weighted chapter progress against TypeScript',
  )
}
