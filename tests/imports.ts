import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { verifyLedgerPapers } from './documents'
import { codec, compareRows, dataset, file, year } from './import-data'
type Client = ReturnType<typeof createSchoolClient>
const asInput = (f: Awaited<ReturnType<typeof file>>, batchId: string) => ({
  batchId,
  type: f.type,
  fileName: f.fileName,
  base64: Buffer.from(f.bytes).toString('base64'),
})
export async function verifyImports(staff: Client, teacher: Client, ref: any) {
  const api = staff.imports,
    academicYearId = year
  await assert.rejects(teacher.imports.history({}), { status: 403 })
  await assert.rejects(api.create({ academicYearId: 'unknown' }), {
    code: 'IMPORT_YEAR_INVALID',
  })
  const batch = await api.create({ academicYearId }),
    batchId = batch.id
  assert.equal(batch.defaultOnExisting, 'M')
  assert.equal(batch.revision, 1)
  const updated = await api.settings({
    batchId,
    defaultOnExisting: 'M',
    enrollmentEffectiveDate: '2026-09-10',
  })
  assert.equal(updated.revision, 2)
  const template = await api.template({ type: 'students', format: 'csv' })
  assert.equal(template.base64, ref.template)
  assert.equal(template.fileName, 'students-v2.csv')
  const files = await dataset()
  const first = asInput(files[0]!, batchId)
  await assert.rejects(api.submit({ ...first, base64: '!' }), {
    code: 'IMPORT_BASE64_INVALID',
  })
  await assert.rejects(teacher.imports.submit(first), { status: 403 })
  const initial = await api.submit(first)
  assert.deepEqual(await api.submit(first), initial)
  let studentFile = ''
  for (const f of files.slice(1)) {
    const saved = await api.submit(asInput(f, batchId))
    if (f.type === 'students') studentFile = saved.fileId
  }
  const preview = await api.validate({ batchId })
  assert.equal(preview.batch.revision, ref.revision)
  assert.deepEqual(compareRows(preview.rows), ref.preview)
  const q = {
    batchId,
    revision: preview.batch.revision,
    previewDigest: preview.batch.previewDigest!,
  }
  await assert.rejects(api.confirm({ ...q, revision: 1 }), {
    code: 'IMPORT_PREVIEW_STALE',
  })
  const run = await api.confirm(q)
  assert.equal(run.state, ref.state)
  assert.equal((await api.confirm(q)).id, run.id)
  for (let n = 0; n < 100; n++) {
    const status = await api.status({ batchId })
    if (status.batch.state !== 'running') break
    await Bun.sleep(150)
  }
  const done = await api.detail({ batchId })
  assert.deepEqual(compareRows(done.rows), ref.completed)
  assert.equal(done.batch.state, 'completed')
  assert.deepEqual(done.counts, ref.counts)
  const row = done.rows.find(
    (r) => r.type === 'students' && r.outcome === 'created',
  )!
  const studentId = row.targetId
  const student = await staff.entities.students.get(studentId)
  assert.equal(student.identifier, 'IMPORT-10')
  const summary = await staff.queries.getStudentFinanceSummary({
    studentId,
    academicYearId,
  })
  assert.deepEqual(
    summary,
    JSON.parse(
      JSON.stringify(ref.account).replaceAll(ref.account.studentId, studentId),
    ),
  )
  await verifyLedgerPapers(
    staff,
    teacher,
    ref,
    studentId,
    done.rows.find((r) => r.type === 'payments')!.targetId,
    done.rows.find((r) => r.type === 'billing')!.targetId,
    summary.accountId!,
  )
  const report = await api.report({
    batchId,
    fileId: studentFile,
    format: 'xlsx',
  })
  const table = await codec.parse({
    fileName: report.fileName,
    bytes: Buffer.from(report.base64, 'base64'),
  })
  assert.equal(table.rows.length, 2)
  assert.ok(
    table.rows.some((r) =>
      r.cells.includes('IMPORT_ON_EXISTING_INVALID:on_existing'),
    ),
  )
  const page = await api.export({
    type: 'students',
    academicYearId,
    limit: 1,
    format: 'csv',
  })
  assert.ok(page.nextCursor)
  const tail = await api.export({
    type: 'students',
    academicYearId,
    limit: 500,
    after: page.nextCursor,
    format: 'csv',
  })
  assert.equal(tail.nextCursor, null)
  const all =
    Buffer.from(page.base64, 'base64').toString() +
    Buffer.from(tail.base64, 'base64').toString()
  assert.ok(all.includes('IMPORT-10'))
  const again = await api.retry({ batchId })
  assert.deepEqual(again.counts, done.counts)
  assert.equal(
    again.rows.find((r) => r.id === row.id)?.operationId,
    row.operationId,
  )
  assert.deepEqual(
    await staff.queries.getStudentFinanceSummary({ studentId, academicYearId }),
    summary,
  )
  const next = (await api.create({ academicYearId })).id
  const duplicate = await api.submit(
    asInput(
      await file(
        'academic_disciplines',
        ['name', 'short_name'],
        [['Applied arts', 'STUDIO']],
      ),
      next,
    ),
  )
  const review = await api.validate({ batchId: next })
  const target = review.rows[0]!
  assert.equal(target.issues[0]?.code, 'IMPORT_TARGET_DECISION_REQUIRED')
  const choice = { batchId: next, rowId: target.id, field: 'target' }
  const choices = await api.candidates(choice)
  assert.equal(choices.candidates[0]?.shortName, 'ART')
  const selected = await api.resolve({
    ...choice,
    revision: choices.revision,
    decision: 'update',
    targetId: choices.candidates[0]!.id,
  })
  assert.equal(selected.rows[0]?.current?.shortName, 'ART')
  assert.equal(selected.rows[0]?.proposed?.shortName, 'STUDIO')
  const corrected = await api.submit({
    ...asInput(
      await file(
        'academic_disciplines',
        ['row_id', 'name', 'short_name'],
        [[target.id, 'Revised arts', 'RART']],
      ),
      next,
    ),
    fileId: duplicate.fileId,
  })
  assert.equal(corrected.revision, 2)
  assert.equal((await api.detail({ batchId: next })).rows[0]?.id, target.id)
  assert.equal((await api.cancel({ batchId: next })).state, 'cancelled')
  assert.equal((await api.history({ limit: 1 })).batches[0]?.id, next)
  assert.equal((await api.history({ before: next })).batches[0]?.id, batchId)
  console.log(
    'PASS Staff spreadsheet revisions, cross-file references, previews, retries, enrollment, payment, guardian links, correction reports and exports against TypeScript',
  )
}
