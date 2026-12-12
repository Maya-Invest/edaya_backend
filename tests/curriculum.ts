import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
function comparable(v: any) {
  return JSON.parse(
    JSON.stringify(v, (key, value) => {
      if (key === 'createdAt') {
        assert.ok(Number.isFinite(Date.parse(value)))
        return 'instant'
      }
      return value
    }),
  )
}
function same(row: any, expected: any) {
  assert.deepEqual(comparable(row), comparable(expected))
}
export async function verifyCurriculum(
  staff: Client,
  teacher: Client,
  guardian: Client,
  r: any,
) {
  const c = staff.commands,
    e = staff.entities
  await assert.rejects(teacher.commands.configureGradeLevel(r.grade), {
    status: 403,
  })
  await assert.rejects(guardian.commands.createClassGroup(r.group), {
    status: 403,
  })
  same(await c.configureGradeLevel(r.grade), r.level)
  const family = await c.configureSubjectCategory(r.category)
  same(family, r.family)
  const filter = { id: family.id }
  assert.deepEqual(await e.subjectCategories.list(filter), [family])
  assert.deepEqual(await e.subjectCategories.one(filter), family)
  assert.deepEqual(await e.subjectCategories.get(family.id), family)
  assert.deepEqual(await e.subjectCategories.count(filter), { count: 1 })
  same(await c.createClassGroup(r.group), r.room)
  same(await c.updateClassGroupConfiguration(r.patch), r.changed)
  same(await c.configureSubject(r.subject), r.course)
  const query = staff.queries
  async function workspace(expected: any, id: string, generated = false) {
    const w = await query.getClassTeachingWorkspace({ classGroupId: id })
    const want = structuredClone(expected)
    assert.equal(w.categoryNameById[family.id], family.name)
    // The reference bootstrap also seeds unused built-in categories with random IDs.
    want.categoryNameById = Object.fromEntries(
      Object.keys(w.categoryNameById).map((key) => [
        key,
        expected.categoryNameById[key],
      ]),
    )
    if (generated) {
      assert.match(w.classSubjectsRaw[0]!.id, /^[a-f0-9-]{36}$/)
      want.classSubjectsRaw[0].id = w.classSubjectsRaw[0]!.id
    }
    same(w, want)
  }
  await workspace(r.workspace, r.group.id)
  await assert.rejects(
    teacher.queries.getClassTeachingWorkspace({ classGroupId: r.group.id }),
    { status: 403 },
  )
  await assert.rejects(c.removeClassGroup({ classGroupId: r.group.id }), {
    code: 'CLASS_GROUP_HAS_DEPENDENCIES',
  })
  await assert.rejects(e.subjectCategories.delete(filter), {
    code: 'SUBJECT_CATEGORY_IN_USE',
  })
  await assert.rejects(e.gradeLevels.delete({ id: r.level.id }), {
    code: 'GRADE_LEVEL_HAS_SUBJECTS',
  })
  await assert.rejects(e.classSubjects.delete({ id: r.activated.id }), {
    code: 'CLASS_SUBJECT_MANAGED_BY_SUBJECT',
  })
  await assert.rejects(e.classSubjects.batchDelete({ ids: [r.activated.id] }), {
    code: 'CLASS_SUBJECT_MANAGED_BY_SUBJECT',
  })
  same(await c.setClassSubjectOffered(r.activate), r.activated)
  await assert.rejects(c.setClassSubjectOffered(r.activate), {
    code: 'SUBJECT_PARTICIPATION_REVISION_CONFLICT',
  })
  same(await c.configureClassSubjectTimetable(r.workload), r.adjusted)
  await assert.rejects(
    c.configureClassSubjectTimetable({ ...r.workload, minPeriodSpan: 4 }),
    { code: 'CLASS_SUBJECT_PERIOD_SPAN_INVALID' },
  )
  await assert.rejects(
    c.updateSubject({ ...r.update, expectedParticipationRevisions: {} }),
    { code: 'SUBJECT_PARTICIPATION_REVISION_CONFLICT' },
  )
  await assert.rejects(c.updateSubject({ ...r.update, reportOrder: 1 }), {
    code: 'REPORT_CONFIGURATION_REVISION_CONFLICT',
  })
  same(await c.updateSubject(r.update), r.amended)
  same(
    await c.createClassGroup({
      ...r.group,
      id: r.other.id,
      name: r.other.name,
    }),
    r.other,
  )
  await workspace(r.next, r.group.id)
  await workspace(r.mirror, r.other.id, true)
  same(await e.gradeLevels.get(r.level.id), r.revision)
  const remove = { subjectId: r.course.id }
  assert.deepEqual(await c.removeSubject(remove), {
    message: 'remove-subject completed',
  })
  for (const classGroupId of [r.group.id, r.other.id]) {
    assert.deepEqual(await e.classSubjects.list({ classGroupId }), [])
    assert.deepEqual(await c.removeClassGroup({ classGroupId }), {
      message: 'remove-class-group completed',
    })
  }
  same(await e.gradeLevels.get(r.level.id), r.final)
  for (const [collection, data] of [
    [e.gradeLevels, r.level],
    [e.subjectCategories, family],
  ] as const) {
    const id = data.id + '-again'
    const row = { ...data, id }
    same(await collection.save(row), row)
    const copy = { ...data, id: id + '2' }
    assert.deepEqual(await collection.batchSave({ entities: [copy] }), {
      ids: [copy.id],
    })
    await collection.batchDelete({ ids: [id, copy.id] })
    await collection.delete({ id: data.id })
    assert.deepEqual(await collection.list({ id: data.id }), [])
  }
  console.log(
    'PASS class setup, subject mirroring, workload, optional policy, revision checks and teaching workspace against TypeScript',
  )
}
