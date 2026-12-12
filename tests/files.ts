import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
const base =
  '../edaya_backend/package/domain-service/tests/fixtures/upload-formats/synthetic.'
export async function verifyFiles(
  staff: Client,
  teacher: Client,
  guardian: Client,
  expected: any,
  origin: string,
  headers: Record<string, string>,
  winner: string,
) {
  const png = await Bun.file(base + 'png').bytes()
  const jpeg = await Bun.file(base + 'jpg').bytes()
  function compare(value: any, reference: any) {
    const normalize = (v: any) =>
      JSON.parse(
        JSON.stringify(v, (k, z) => {
          if (['createdAt', 'updatedAt', 'reviewedAt'].includes(k)) {
            assert.ok(Number.isFinite(Date.parse(z)))
            return 'timestamp'
          }
          if (k === 'id' && z.startsWith('sps-')) return 'submission'
          return z
        }),
      )
    assert.deepEqual(normalize(value), normalize(reference))
  }
  async function put(
    intent: any,
    data: Uint8Array,
    status = 204,
    headers = intent.headers,
  ) {
    assert.ok(intent.uploadUrl.startsWith(origin + '/core/files/memory/'))
    const resp = await fetch(intent.uploadUrl, {
      method: 'PUT',
      headers,
      body: data,
    })
    assert.equal(resp.status, status, await resp.text())
  }
  async function get(url: string, content: Uint8Array) {
    assert.ok(url.startsWith(origin + '/core/files/memory/'))
    const r = await fetch(url)
    assert.equal(r.status, 200)
    assert.equal(r.headers.get('cache-control'), 'private, no-store')
    assert.deepEqual(new Uint8Array(await r.arrayBuffer()), content)
  }
  const { signature, clear, logo, photo } = expected
  const { commands: t } = teacher,
    { commands: g } = guardian,
    { commands: c } = staff
  const key = { attachmentId: signature.attachmentId }
  await assert.rejects(c.createTeacherSignatureUpload(signature), {
    status: 403,
  })
  const sig = await t.createTeacherSignatureUpload(signature)
  assert.equal(
    (await t.createTeacherSignatureUpload(signature)).storageKey,
    sig.storageKey,
  )
  await assert.rejects(
    t.createTeacherSignatureUpload({ ...signature, fileName: 'other.png' }),
    { code: 'ATTACHMENT_UPLOAD_CONFLICT' },
  )
  await assert.rejects(t.completeTeacherSignatureUpload(key), {
    code: 'ATTACHMENT_OBJECT_NOT_FOUND',
  })
  await put(sig, png.subarray(1), 409)
  await put(sig, png, 409, { 'Content-Type': 'image/jpeg' })
  assert.equal((await fetch(sig.uploadUrl)).status, 403)
  const altered = Uint8Array.from(png)
  altered[altered.length - 5] ^= 255
  await put(sig, altered)
  await assert.rejects(t.completeTeacherSignatureUpload(key), {
    code: 'ATTACHMENT_CONTENT_INVALID',
  })
  await put(sig, png)
  await assert.rejects(c.completeTeacherSignatureUpload(key), { status: 403 })
  const signed = await t.completeTeacherSignatureUpload(key)
  assert.equal(signed.signatureAttachmentId, expected.signed)
  await put(sig, altered, 403)
  await assert.rejects(staff.files.getDownloadUrl(key), { status: 403 })
  const { downloadUrl } = await teacher.files.getDownloadUrl(key)
  await get(downloadUrl, png)
  assert.equal((await fetch(downloadUrl + 'x')).status, 403)
  await assert.rejects(
    t.clearTeacherSignature({ ...clear, attachmentId: 'stale' }),
    { code: 'TEACHER_SIGNATURE_CHANGED' },
  )
  const removed = await t.clearTeacherSignature(clear)
  assert.equal(removed.signatureAttachmentId, expected.cleared)
  assert.deepEqual(await t.clearTeacherSignature(clear), removed)
  assert.deepEqual(await t.completeTeacherSignatureUpload(key), removed)
  const schoolId = 'eden'
  await assert.rejects(g.createSchoolIssuanceAssetUpload(logo), { status: 403 })
  const brand = await c.createSchoolIssuanceAssetUpload(logo)
  await put(brand, jpeg)
  const { attachmentId, ...metadata } = logo
  const asset = await c.completeSchoolIssuanceAssetUpload({
    ...metadata,
    schoolId,
    ownerId: schoolId,
    ownerKind: 'school',
    id: attachmentId,
    storageKey: brand.storageKey,
    status: 'ready',
  })
  compare(asset, expected.asset)
  await assert.rejects(guardian.files.getDownloadUrl({ attachmentId }), {
    status: 403,
  })
  const image = await fetch(
    origin + '/core/files/' + attachmentId + '/content',
    { headers, redirect: 'manual' },
  )
  assert.equal(image.status, 302)
  await get(image.headers.get('location')!, jpeg)
  const unbranded = await c.clearSchoolIssuanceAsset({ purpose: logo.purpose })
  assert.equal(unbranded.issuanceAssetVersion, expected.version)
  assert.equal((await fetch(image.headers.get('location')!)).status, 404)
  const child = { studentId: photo.ownerId, academicYearId: 'y1' }
  const read = () => guardian.queries.getGuardianChildPhoto(child)
  await assert.rejects(
    guardian.queries.getGuardianChildPhoto({ ...child, studentId: 's3' }),
    { status: 403 },
  )
  await assert.rejects(
    g.createProfilePhotoUpload({ ...photo, ownerId: 's3' }),
    { status: 403 },
  )
  await assert.rejects(
    g.createProfilePhotoUpload({ ...photo, mimeType: 'image/png' }),
    { code: 'UPLOAD_MIME_TYPE_NOT_ALLOWED' },
  )
  await assert.rejects(
    g.createProfilePhotoUpload({ ...photo, sizeBytes: 9_000_000 }),
    { code: 'UPLOAD_SIZE_NOT_ALLOWED' },
  )
  async function portrait(
    client: Client,
    id: string,
    ownerKind = 'student',
    ownerId = child.studentId,
  ) {
    const { attachmentId, ...input } = {
      ...photo,
      attachmentId: id,
      ownerKind,
      ownerId,
    }
    const intent = await client.commands.createProfilePhotoUpload({
      ...input,
      attachmentId,
    })
    await put(intent, jpeg)
    const data = {
      ...input,
      schoolId,
      id,
      storageKey: intent.storageKey,
      status: 'ready',
    }
    await assert.rejects(
      client.commands.completeProfilePhotoUpload({
        ...data,
        fileUrl: 'https://example.org',
      }),
      { code: 'ATTACHMENT_UPLOAD_CONFLICT' },
    )
    const complete = await client.commands.completeProfilePhotoUpload(data)
    assert.deepEqual(
      await client.commands.completeProfilePhotoUpload(data),
      complete,
    )
    assert.notEqual(complete.storageKey, intent.storageKey)
    return complete
  }
  const first = await portrait(guardian, 'portrait')
  compare(first, expected.file)
  const id = { id: first.id }
  const view = guardian.entities.attachments
  assert.deepEqual(await view.list(id), [first])
  assert.deepEqual(await view.one(id), first)
  assert.equal((await view.count(id)).count, 1)
  assert.deepEqual(await view.get(id.id), first)
  const own = { guardianId: 'guardian-id' }
  await assert.rejects(
    g.updateGuardianProfile({
      ...own,
      photoUrl: '/core/files/portrait/content',
    }),
    { code: 'PROFILE_PHOTO_URL_INVALID' },
  )
  await portrait(guardian, 'my-portrait', 'guardian', own.guardianId)
  const photoUrl = '/core/files/my-portrait/content'
  assert.equal(
    (await g.updateGuardianProfile({ ...own, photoUrl })).photoUrl,
    photoUrl,
  )
  await g.updateGuardianProfile({ ...own, photoUrl: null })
  const submit = (requestId: string, attachmentId: string) =>
    g.submitStudentPhoto({
      requestId,
      studentId: child.studentId,
      attachmentId,
    })
  const row = await submit('initial', first.id)
  assert.deepEqual(await submit('initial', first.id), row)
  compare(row, expected.first)
  compare(await read(), expected.pending)
  const filter = { studentId: child.studentId, status: 'pending' }
  const queue = staff.entities.studentPhotoSubmissions
  assert.deepEqual(await queue.list(filter), [row])
  assert.deepEqual(
    await guardian.entities.studentPhotoSubmissions.list(filter),
    [row],
  )
  assert.equal((await queue.count(filter)).count, 1)
  assert.deepEqual(await queue.one(filter), row)
  assert.deepEqual(await queue.get(row.id), row)
  const previous = await staff.files.getDownloadUrl({ attachmentId: first.id })
  await get(previous.downloadUrl, jpeg)
  const cancel = {
    requestId: 'withdraw',
    submissionId: row.id,
    expectedVersion: 1,
  }
  await assert.rejects(
    g.withdrawStudentPhotoSubmission({ ...cancel, expectedVersion: 2 }),
    { code: 'STUDENT_PHOTO_VERSION_CONFLICT' },
  )
  compare(await g.withdrawStudentPhotoSubmission(cancel), expected.withdraw)
  assert.equal((await fetch(previous.downloadUrl)).status, 404)
  const second = await submit(
    'again',
    (await portrait(guardian, 'portrait-2')).id,
  )
  const reject = {
    requestId: 'reject',
    submissionId: second.id,
    expectedVersion: 1,
    decision: 'reject' as const,
  }
  await assert.rejects(c.reviewStudentPhoto(reject), {
    code: 'STUDENT_PHOTO_REJECTION_REASON_REQUIRED',
  })
  compare(
    await c.reviewStudentPhoto({
      ...reject,
      rejectionReason: '  Out of focus ',
    }),
    expected.reject,
  )
  compare(await read(), expected.rejection)
  const third = await submit(
    'last',
    (await portrait(guardian, 'portrait-3')).id,
  )
  const approval = {
    ...reject,
    decision: 'approve' as const,
    submissionId: third.id,
    requestId: 'approve',
  }
  await assert.rejects(g.reviewStudentPhoto(approval), { status: 403 })
  const approved = await c.reviewStudentPhoto(approval)
  compare(approved, expected.approve)
  assert.deepEqual(await c.reviewStudentPhoto(approval), approved)
  compare(await read(), expected.visible)
  const published = {
    studentId: child.studentId,
    attachmentId: third.attachmentId,
  }
  const grants = await staff.queries.getStudentPortraitGrants({
    photos: [
      published,
      published,
      { ...published, studentId: 's3' },
      { ...published, attachmentId: first.id },
    ],
  })
  assert.equal(grants.grants.length, 1)
  assert.equal(grants.grants[0].checksum, first.checksum)
  await get(grants.grants[0].downloadUrl, jpeg)
  const direct = await portrait(staff, 'staff-portrait')
  const apply = { ...published, attachmentId: direct.id, requestId: 'publish' }
  const applied = await c.publishStudentPhoto(apply)
  assert.deepEqual(await c.publishStudentPhoto(apply), applied)
  assert.equal(applied.photoAttachmentId, direct.id)
  assert.equal((await read()).student.photoUrl, applied.photoUrl)
  const live = await guardian.files.getDownloadUrl({ attachmentId: direct.id })
  await get(live.downloadUrl, jpeg)
  console.log(
    'PASS R2 grants, private signatures, school assets, upload validation, withdrawal, review, publication, replay and guardian portrait previews against TypeScript',
  )
  if (winner !== child.studentId) {
    const another = await portrait(staff, 'sibling-portrait', 'student', winner)
    await c.publishStudentPhoto({
      requestId: 'another',
      studentId: winner,
      attachmentId: another.id,
    })
  }
  return live.downloadUrl
}
