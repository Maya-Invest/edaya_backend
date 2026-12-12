import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import {
  AttachmentOwnerKind,
  AttachmentStatus,
  type createInMemoryFileStorage,
} from '../../edaya_backend/package/domain-core/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function filesReference(
  f: Fixture,
  teacher: Fixture['app'],
  storage: ReturnType<typeof createInMemoryFileStorage>,
) {
  const studentId = 's1',
    schoolId = 'eden',
    academicYearId = 'y1'
  const guardian = f.forActor(
    createGuardianActorMetadata({
      schoolId,
      academicYearId,
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'portraits',
      authenticatedAt: new Date(),
    }),
  )
  const base =
    '../edaya_backend/package/domain-service/tests/fixtures/upload-formats/synthetic.'
  const png = await Bun.file(base + 'png').bytes(),
    jpg = await Bun.file(base + 'jpg').bytes()
  const t = teacher.documentsWorkflow,
    staff = f.app.documentsWorkflow,
    g = guardian.studentWorkflow
  const signature = {
    attachmentId: 'personal',
    fileName: 'signature.png',
    mimeType: 'image/png' as const,
    sizeBytes: png.length,
  }
  const sig = await t.createTeacherSignatureUpload(signature)
  await storage.putObject({
    key: sig.storageKey,
    body: png,
    contentType: signature.mimeType,
  })
  const signed = await t.completeTeacherSignatureUpload({
    attachmentId: signature.attachmentId,
  })
  const clear = { requestId: 'clear', attachmentId: signature.attachmentId }
  const cleared = await t.clearTeacherSignature(clear)
  const jpeg = {
    mimeType: 'image/jpeg',
    sizeBytes: jpg.length,
    fileName: 'photo.jpg',
  }
  const logo = {
    ...jpeg,
    attachmentId: 'school-mark',
    purpose: 'school.logo' as const,
  }
  const mark = await staff.createSchoolIssuanceAssetUpload(logo)
  await storage.putObject({
    key: mark.storageKey,
    body: jpg,
    contentType: jpeg.mimeType,
  })
  const asset = await staff.completeSchoolIssuanceAssetUpload({
    ...jpeg,
    id: logo.attachmentId,
    schoolId,
    ownerKind: AttachmentOwnerKind.School,
    ownerId: schoolId,
    storageKey: mark.storageKey,
    purpose: logo.purpose,
    status: AttachmentStatus.Ready,
  })
  const unbranded = await staff.clearSchoolIssuanceAsset({
    purpose: logo.purpose,
  })
  const photo = {
    ...jpeg,
    attachmentId: 'portrait',
    ownerKind: AttachmentOwnerKind.Student,
    ownerId: studentId,
  }
  const complete = async (attachmentId: string) => {
    const intent = await g.createProfilePhotoUpload({ ...photo, attachmentId })
    await storage.putObject({
      key: intent.storageKey,
      body: jpg,
      contentType: jpeg.mimeType,
    })
    return g.completeProfilePhotoUpload({
      ...jpeg,
      id: attachmentId,
      schoolId,
      ownerKind: photo.ownerKind,
      ownerId: studentId,
      storageKey: intent.storageKey,
      status: AttachmentStatus.Ready,
    })
  }
  const file = await complete('portrait')
  const submit = (requestId: string, attachmentId: string) =>
    g.submitStudentPhoto({ studentId, attachmentId, requestId })
  const read = () =>
    guardian.getGuardianChildPhoto({ studentId, academicYearId })
  const first = await submit('initial', file.id)
  const pending = await read()
  const withdraw = await g.withdrawStudentPhotoSubmission({
    requestId: 'withdraw',
    submissionId: first.id,
    expectedVersion: 1,
  })
  const second = await submit('again', (await complete('portrait-2')).id)
  const reject = await f.app.studentWorkflow.reviewStudentPhoto({
    requestId: 'reject',
    submissionId: second.id,
    expectedVersion: 1,
    decision: 'reject',
    rejectionReason: '  Out of focus ',
  })
  const rejection = await read()
  const third = await submit('last', (await complete('portrait-3')).id)
  const approve = await f.app.studentWorkflow.reviewStudentPhoto({
    requestId: 'approve',
    submissionId: third.id,
    expectedVersion: 1,
    decision: 'approve',
  })
  const visible = await read()
  return {
    signature,
    signed: signed.signatureAttachmentId,
    clear,
    cleared: cleared.signatureAttachmentId,
    logo,
    asset: asset.data,
    version: unbranded.issuanceAssetVersion,
    photo,
    file: file.data,
    first: first.data,
    pending,
    withdraw: withdraw.data,
    reject: reject.data,
    rejection,
    approve: approve.data,
    visible,
  }
}
