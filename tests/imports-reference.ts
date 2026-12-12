import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { PostgresImportStore } from '../../edaya_backend/package/adaptor-postgres/src/stores/import-store'
import { PostgresCommandJournal } from '../../edaya_backend/package/adaptor-postgres/src/stores/command-journal-store'
import {
  SchoolApplication,
  dispatchSchoolImports,
} from '../../edaya_backend/package/domain-service/src/index'
import {
  createInMemoryFileStorage,
  noOpNotificationGateway,
} from '../../edaya_backend/package/domain-core/src/index'
import { createTestStaffActor } from '../../edaya_backend/package/domain-service/tests/support/test-actor'
import { codec, dataset, year, compareRows } from './import-data'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
import { dispatchDocumentRender } from '../../edaya_backend/package/domain-service/src/capabilities/documents/durable-document-render'
export async function importsReference(f: Fixture, renders: any[]) {
  const application = new SchoolApplication({
    repositories: f.schoolRepositories,
    atomicExecution: f.atomicExecution,
    commandJournal: new PostgresCommandJournal(),
    durableWork: f.durableWork,
    fileStorage: createInMemoryFileStorage(),
    notificationGateway: noOpNotificationGateway,
    importPersistence: new PostgresImportStore(),
    importFormat: codec,
  })
  const app = application.forActor({
    ...createTestStaffActor('eden', 'staff-id'),
    academicYearId: year,
  })
  const api = app.imports
  const batch = await api.create({ academicYearId: year }),
    batchId = batch.id
  await api.settings({
    batchId,
    defaultOnExisting: 'M',
    enrollmentEffectiveDate: '2026-09-10',
  })
  for (const input of await dataset()) await api.submit({ ...input, batchId })
  const preview = await api.validate({ batchId })
  const { revision, previewDigest } = preview.batch
  const running = await api.confirm({
    batchId,
    revision,
    previewDigest: previewDigest!,
  })
  for (let n = 0; n < 6; n++) {
    await dispatchSchoolImports(application)
    if ((await api.status(batchId)).batch.state !== 'running') break
  }
  const d = await api.detail(batchId)
  const template = Buffer.from(await api.template('students', 'csv')).toString(
    'base64',
  )
  const student = d.rows.find(
    (r) => r.type === 'students' && r.outcome === 'created',
  )
  const account = student
    ? await app.financeWorkflow.getStudentFinanceSummary({
        studentId: student.targetId,
        academicYearId: year,
      })
    : null
  const receipt = d.rows.find((row) => row.type === 'payments')!.targetId
  const billing = d.rows.find((row) => row.type === 'billing')!.targetId
  const docs = f.app.documentsWorkflow
  const commands = [
    'receipt',
    'settlement-quittance',
    'invoice',
    'payment-reminder',
    'account-statement',
  ].map((name, i) => ({
    id: 'paper-' + name,
    requestId: 'issue-' + name,
    templateKey: name + '.v1',
    sourceId: i < 2 ? receipt : account!.accountId,
    locale: i % 2 ? 'fr' : 'en',
  }))
  for (const cmd of commands) await docs.requestDocumentIssuance(cmd as any)
  for (let i = 0; i < 3; i++) await dispatchDocumentRender(f.application)
  const ready = await Promise.all(
    commands.map((cmd) => docs.getDocumentIssuance({ id: cmd.id })),
  )
  const papers = {
    commands,
    ready,
    receipt,
    billing,
    data: commands.map(
      (c) => renders.find((v) => v.templateKey === c.templateKey)?.payload,
    ),
  }
  return {
    papers,
    template,
    revision,
    state: running.state,
    preview: compareRows(preview.rows),
    counts: d.counts,
    completed: compareRows(d.rows),
    account,
  }
}
