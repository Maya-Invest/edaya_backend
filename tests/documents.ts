import assert from 'node:assert/strict'
import { documentService, payload } from '../bindings/documents'
import { createStubPdfRenderer } from '../../edaya_backend/package/adaptor-docs/src/adapters/stub-pdf-renderer'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
const chrome = process.argv.includes('--browser')
// Keep one process per suite, isolating each document in its own browser context.
function startBrowser() {
  const task = Bun.spawn(['node', 'tests/render.mjs'], {
    stdin: 'pipe',
    stdout: 'pipe',
    stderr: 'inherit',
  })
  const reader = task.stdout.getReader()
  return {
    async render(input: unknown) {
      task.stdin.write(JSON.stringify(input) + '\n')
      await task.stdin.flush()
      let line = ''
      while (!line.endsWith('\n')) {
        const { value, done } = await reader.read()
        if (done) throw new Error('PDF renderer closed unexpectedly')
        line += new TextDecoder().decode(value)
      }
      return Uint8Array.from(Buffer.from(line.trim(), 'base64'))
    },
    async close() {
      task.stdin.end()
      assert.equal(await task.exited, 0)
    },
  }
}
let active: ReturnType<typeof startBrowser> | undefined
let serial = Promise.resolve()
const renderer = documentService(
  chrome
    ? {
        async render(input) {
          const job = serial.then(() =>
            (active ??= startBrowser()).render(input),
          )
          serial = job.then(
            () => {},
            () => {},
          )
          return job
        },
      }
    : createStubPdfRenderer(),
)
export async function closeRenderer() {
  await serial
  await active?.close()
}
const rendered = new Map<string, unknown>()
let continueCorrection!: () => void
const gate = new Promise<void>((done) => {
  continueCorrection = done
})
export function releaseCorrection() {
  continueCorrection()
}
const failFirst = new Set(['official', 'operator-trial'])
export async function documentBinding(req: Request) {
  try {
    const data = (await req.clone().json()) as any
    if (data.document.sourceVersion.includes(':comments:')) await gate
    if (failFirst.delete(data.document.id)) {
      return new Response(null, { status: 503 })
    }
    rendered.set(data.document.id, JSON.parse(JSON.stringify(payload(data))))
    return await renderer(req)
  } catch (error) {
    console.error(error)
    return new Response(null, { status: 500 })
  }
}
export async function waitDocument(staff: Client, id: string) {
  for (let i = 0; i < 150; i++) {
    const doc = await staff.queries.getDocumentIssuance({ id })
    if (!['requested', 'rendering'].includes(doc.status)) return doc
    await Bun.sleep(200)
  }
  throw new Error('Timed out rendering ' + id)
}
export async function verifyDocuments(
  staff: Client,
  teacher: Client,
  guardian: Client,
  expected: any,
  studentId: string,
  profileId: string,
  origin: string,
  auditor: any,
) {
  const { queries: q, commands: c } = staff
  assert.deepEqual(await q.listDocumentTemplates({}), expected.catalog)
  assert.deepEqual(
    await teacher.queries.listDocumentTemplates({}),
    expected.operations,
  )
  assert.deepEqual(
    await guardian.queries.listDocumentTemplates({}),
    expected.visible,
  )
  const child = { studentId, academicYearId: 'y1' }
  const read = () => guardian.queries.getGuardianPapers(child)
  const adapt = (v: any) =>
    JSON.parse(
      JSON.stringify(v, (k, z) =>
        typeof z === 'string'
          ? z
              .replaceAll('portrait-3', profileId)
              .replaceAll('s1', studentId)
              .replaceAll(
                'Ben Test',
                studentId === 's2' ? 'Ann Test' : 'Ben Test',
              )
          : z,
      ),
    )
  const scrub = (v: any) =>
    JSON.parse(
      JSON.stringify(v, (k, z) => {
        if (k === 'createdAt') {
          assert.ok(Number.isFinite(Date.parse(z)))
          return 'time'
        }
        if (k === 'artifactAttachmentId') {
          assert.ok(z)
          return 'artifact'
        }
        return z
      }),
    )
  const commands = adapt(expected.commands)
  const [cert] = commands
  await assert.rejects(guardian.commands.requestDocumentIssuance(cert), {
    status: 403,
  })
  await assert.rejects(teacher.commands.requestDocumentIssuance(cert), {
    status: 403,
  })
  assert.deepEqual((await read()).items, [])
  for (const [i, command] of commands.entries()) {
    const caller = command.id === 'list' ? teacher : staff
    const saved = await caller.commands.requestDocumentIssuance(command)
    assert.deepEqual(scrub(saved), scrub(adapt(expected.requested[i])))
  }
  const bad = await waitDocument(staff, 'official')
  assert.equal(bad.status, 'failed')
  assert.equal(bad.failureCode, 'DOCUMENT_RENDER_UNAVAILABLE')
  await assert.rejects(
    guardian.queries.getDocumentIssuance({ id: 'official' }),
    { status: 403 },
  )
  const again = { issuanceId: 'official', requestId: 'repeat' }
  const retried = await c.retryDocumentIssuance(again)
  assert.equal(retried.number, bad.number)
  assert.equal(retried.status, 'requested')
  for (const [i, cmd] of commands.entries()) {
    const row = await waitDocument(staff, cmd.id)
    assert.deepEqual(scrub(row), scrub(adapt(expected.ready[i])))
    const sample = expected.data[cmd.templateKey]
    assert.deepEqual(
      rendered.get(cmd.id),
      JSON.parse(
        JSON.stringify(sample, (k, v) =>
          typeof v === 'string' && !k.endsWith('Url')
            ? v.replaceAll(
                'Ben Test',
                studentId === 's2' ? 'Ann Test' : 'Ben Test',
              )
            : v,
        ),
      ),
    )
  }
  assert.deepEqual(await read(), adapt(expected.papers))
  const highlights = async () =>
    (
      await guardian.queries.getGuardianHighlights({
        ...child,
        day: '2026-09-01',
        classGroupId: 'a',
      })
    ).cards
  assert.equal((await highlights()).documents, (await read()).items.length)
  await assert.rejects(
    guardian.queries.getGuardianPapers({ ...child, cursor: 'bad' }),
    { status: 400 },
  )
  await assert.rejects(
    guardian.queries.getGuardianPapers({ ...child, studentId: 's3' }),
    { status: 403 },
  )
  assert.equal(
    (await guardian.queries.listDocumentIssuances(child)).filter(
      (v) => v.templateKey !== 'report-card.v1',
    ).length,
    4,
  )
  const roster = await teacher.queries.getDocumentIssuance({ id: 'list' })
  assert.equal(roster.status, 'ready')
  await assert.rejects(guardian.queries.getDocumentIssuance({ id: 'list' }), {
    status: 403,
  })
  const single = await guardian.queries.grantDocumentDownload({
    id: 'official',
  })
  assert.equal(
    single.fileName,
    'Schooling-certificate-SCHOOLIN-2026-2027-000001.pdf',
  )
  const group = await q.grantDocumentBundleDownload({
    issuanceIds: [
      'official',
      'student-card',
      'roll',
      'list',
      'meeting',
      'enrolment',
    ],
  })
  assert.equal(group.items.length, 6)
  for (const grant of group.items) {
    assert.ok(grant.downloadUrl.startsWith(origin + '/core/files/memory/'))
    const download = await fetch(grant.downloadUrl)
    assert.equal(download.status, 200)
    assert.equal(download.headers.get('Content-Type'), 'application/pdf')
    const bytes = await download.bytes()
    assert.equal(new TextDecoder().decode(bytes.slice(0, 5)), '%PDF-')
    if (chrome) await Bun.write('.local/' + grant.issuanceId + '.pdf', bytes)
  }
  assert.equal((await c.requestDocumentIssuance(cert)).status, 'ready')
  const batch = await c.requestDocumentIssuanceBatch({
    requestId: 'forms',
    templateKey: 'schooling-certificate.v1',
    items: [
      { requestId: 'another', sourceId: cert.sourceId },
      { requestId: 'unknown', sourceId: 'no-enrollment' },
    ],
  })
  assert.equal(batch.items[0].status, 'requested')
  assert.equal(batch.items[1].failureCode, 'DOCUMENT_SOURCE_MISSING')
  const reissued = await waitDocument(staff, batch.items[0].issuanceId!)
  assert.equal(reissued.number, 'SCHOOLIN-2026-2027-000002')
  const prior = await c.correctDocumentIssuance({
    requestId: 'correct-record',
    issuanceId: 'enrolment',
    templateKey: 'enrollment-record.v1',
    sourceId: cert.sourceId,
  })
  assert.equal(prior.replacesIssuanceId, 'enrolment')
  assert.equal((await waitDocument(staff, prior.id)).status, 'ready')
  assert.equal(
    (await q.getDocumentIssuance({ id: 'enrolment' })).status,
    'superseded',
  )
  const cancel = {
    issuanceId: 'official',
    reason: 'Cancelled',
    requestId: 'cancel',
  }
  await assert.rejects(teacher.commands.voidDocumentIssuance(cancel), {
    status: 403,
  })
  const voided = await c.voidDocumentIssuance(cancel)
  assert.equal(voided.status, 'voided')
  assert.deepEqual(await c.voidDocumentIssuance(cancel), voided)
  assert.equal((await fetch(single.downloadUrl)).status, 403)
  assert.equal(
    (await read()).items.some((v) => v.id === 'official'),
    false,
  )
  assert.equal((await highlights()).documents, (await read()).items.length)
  const id = 'operator-trial'
  const scheduled = await c.requestDocumentIssuance({
    ...cert,
    id,
    requestId: id,
  })
  const broken = await waitDocument(staff, id)
  assert.equal(broken.status, 'failed')
  let job
  const operations = async () =>
    (
      await auditor.listOperations({
        schoolId: 'eden',
        kind: 'document.render',
        failureCode: 'DOCUMENT_RENDER_UNAVAILABLE',
        retryable: true,
      })
    ).items
  for (let i = 0; i < 50; i++) {
    job = (await operations())[0]
    if (job) break
    await Bun.sleep(100)
  }
  assert.ok(job)
  const input = {
    id: job.id,
    schoolId: 'eden',
    updatedAt: job.updatedAt,
    reason: 'Renderer available',
    requestId: 'resume-operator-trial',
  }
  assert.deepEqual(
    await Promise.all([
      auditor.retryOperation(input),
      auditor.retryOperation(input),
    ]),
    [{ accepted: true }, { accepted: true }],
  )
  for (let i = 0; i < 100; i++) {
    if ((await q.getDocumentIssuance({ id })).status !== 'failed') break
    await Bun.sleep(100)
  }
  const recovered = await waitDocument(staff, id)
  assert.equal(recovered.status, 'ready')
  assert.equal(recovered.number, scheduled.number)
  assert.deepEqual(await operations(), [])
  console.log(
    'PASS Admin retries a failed school render, preserves its number and receives one successful artifact',
  )
  console.log(
    'PASS catalog, six template inputs, document numbering, retry, downloads, correction, void and live Guardian paper grants against TypeScript',
  )
}
export async function verifyBulletins(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
  id: string,
) {
  const all = await staff.queries.listDocumentIssuances({
    templateKey: 'report-card.v1',
  })
  const normalized = (docs: any[]) => {
    const names = new Map(docs.map((r) => [r.id, r.number]))
    return JSON.parse(
      JSON.stringify(
        [...docs].sort((a, b) => a.number.localeCompare(b.number)),
        (k, v) => {
          if (k === 'createdAt' || k === 'artifactAttachmentId') {
            assert.ok(v)
            return k
          }
          if (k === 'sourceVersion') return v.replace(/^[^Z]*Z:/, 'time:')
          if (k === 'studentId') return v === studentId ? 's1' : v
          return names.get(v) ?? v
        },
      ),
    )
  }
  assert.deepEqual(normalized(all), normalized(expected.reports))
  const actual = rendered.get(id)
  const sample = expected.data['report-card.v1']
  assert.deepEqual(actual, {
    ...sample,
    studentName: studentId === 's2' ? 'Ann Test' : 'Ben Test',
  })
  await assert.rejects(teacher.queries.grantDocumentDownload({ id }), {
    status: 403,
  })
  const { downloadUrl } = await guardian.queries.grantDocumentDownload({ id })
  const response = await fetch(downloadUrl)
  assert.equal(response.status, 200)
  const bytes = await response.bytes()
  assert.equal(new TextDecoder().decode(bytes.slice(0, 5)), '%PDF-')
  if (chrome) await Bun.write('.local/report.pdf', bytes)
  console.log(
    'PASS automatic bulletin numbering, supersession, corrected PDF and delayed family visibility against TypeScript',
  )
  return downloadUrl
}
export async function verifyLedgerPapers(
  staff: Client,
  teacher: Client,
  ref: any,
  student: string,
  payment: string,
  charge: string,
  accountId: string,
) {
  const papers = ref.papers
  const allocation = (
    await staff.queries.getPaymentSettlementHistory({ accountId })
  ).allocations.find((v) => v.causedByPaymentId === payment)!
  assert.ok(allocation)
  const oldAllocation = papers.ready[0].sourceVersion.split(':').at(-1)
  const adapt = (v: any) =>
    JSON.parse(
      JSON.stringify(v)
        .replaceAll(ref.account.studentId, student)
        .replaceAll(papers.billing, charge)
        .replaceAll(papers.receipt, payment)
        .replaceAll(oldAllocation, allocation.id),
    )
  const [first, ...rest] = adapt(papers.commands)
  await assert.rejects(teacher.commands.requestDocumentIssuance(first), {
    status: 403,
  })
  await assert.rejects(
    staff.commands.requestDocumentIssuance({
      ...first,
      requestId: 'bad-receipt',
      sourceId: 'bank',
    }),
    { code: 'DOCUMENT_SOURCE_MISSING' },
  )
  for (const cmd of [first, ...rest])
    await staff.commands.requestDocumentIssuance(cmd)
  for (const [i, cmd] of [first, ...rest].entries()) {
    const item = await waitDocument(staff, cmd.id)
    assert.equal(item.status, 'ready', JSON.stringify(item))
    const { createdAt, artifactAttachmentId, ...restItem } = item
    const {
      createdAt: _,
      artifactAttachmentId: __,
      ...expected
    } = adapt(papers.ready[i])
    assert.ok(artifactAttachmentId && Date.parse(createdAt))
    assert.deepEqual(restItem, expected)
    assert.deepEqual(rendered.get(cmd.id), adapt(papers.data[i]))
  }
  console.log(
    'PASS issued receipts, settlements, invoices, overdue reminders and statements with ledger amounts and localized renderer inputs compared with TypeScript',
  )
}
export async function verifySchoolPapers(
  staff: Client,
  teacher: Client,
  expected: any,
  student: string,
) {
  const [incident, logbook, transcript] = expected.commands
  for (const cmd of [incident, transcript])
    await assert.rejects(teacher.commands.requestDocumentIssuance(cmd), {
      status: 403,
    })
  await assert.rejects(
    staff.commands.requestDocumentIssuance({
      ...logbook,
      classSubjectId: 'missing',
    }),
    { status: 403 },
  )
  for (const cmd of expected.commands)
    await staff.commands.requestDocumentIssuance(cmd)
  for (const [i, cmd] of expected.commands.entries()) {
    const item = await waitDocument(staff, cmd.id)
    assert.equal(item.status, 'ready', JSON.stringify(item))
    const normalized = (v: any) =>
      JSON.parse(
        JSON.stringify(v, (k, x) => {
          if (k === 'createdAt' || k === 'artifactAttachmentId') {
            assert.ok(x)
            return k
          }
          if (k === 'sourceVersion')
            return x.replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, 'time')
          if (k === 'studentId' && x === 's1') return student
          return typeof x === 'string' && student === 's2'
            ? x.replaceAll('Ben Test', 'Ann Test')
            : x
        }),
      )
    assert.deepEqual(
      normalized(rendered.get(cmd.id)),
      normalized(expected.data[i]),
    )
    assert.deepEqual(normalized(item), normalized(expected.ready[i]))
  }
  await assert.rejects(
    teacher.queries.grantDocumentDownload({ id: incident.id }),
    { status: 403 },
  )
  console.log(
    'PASS incident signatures, chapter logbook digest and annual transcript compared with TypeScript',
  )
}
export async function verifyArchives(staff: Client, ref: any) {
  const [annual] = ref.commands
  await assert.rejects(
    staff.commands.requestDocumentIssuance({ ...annual, sourceId: 'bulletin' }),
    { code: 'DOCUMENT_SOURCE_MISSING' },
  )
  for (const cmd of ref.commands)
    await staff.commands.requestDocumentIssuance(cmd)
  for (const [i, cmd] of ref.commands.entries()) {
    const item = await waitDocument(staff, cmd.id)
    assert.equal(item.status, 'ready', JSON.stringify(item))
    const normalize = (r: any) => {
      const { createdAt, artifactAttachmentId, ...body } = r
      assert.ok(Date.parse(createdAt) && artifactAttachmentId)
      if (i === 0) {
        assert.match(body.sourceVersion, /^[a-f0-9]{64}$/)
        body.sourceVersion = 'hash'
      }
      return body
    }
    assert.deepEqual(rendered.get(cmd.id), ref.data[i])
    assert.deepEqual(normalize(item), normalize(ref.ready[i]))
    assert.deepEqual(await staff.commands.requestDocumentIssuance(cmd), item)
  }
  console.log(
    'PASS annual results retain published grades after term revisions, withdrawal and both timetable PDFs compared with TypeScript',
  )
}
