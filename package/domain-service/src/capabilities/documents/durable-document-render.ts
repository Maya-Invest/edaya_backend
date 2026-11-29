/* eslint-disable dot-notation -- TypeScript requires bracket access for command-owned payload index signatures. */
import type { ClaimedDurableWork, DocumentIssuance } from '@edaya/core'
import type { SchoolApplication } from '../../services/school-application'
import { createSystemActorMetadata } from '@edaya/authorization'
import {
  Attachment,
  AttachmentOwnerKind,
  AttachmentStatus,
  BusinessRuleViolationError,
  DOCUMENT_FAILURES,
  DOCUMENT_ISSUANCE_CAPABILITY,
  DOCUMENT_ISSUANCE_PURPOSE,
  DocumentIssuanceStatus,
  resourceAccessScope,
} from '@edaya/core'
import { validateAttachmentSave } from '../../services/entities/config/school/attachment'
import { hydrateReportRevision } from '../academics/report-comment-revisions'
import { buildStorageKey } from '../files/build-storage-key'
import { REPORT_CARD_PUBLISHED_EVENT_KEY, runWorkflowNotifications } from '../notifications'
import { DurableWorkFailure, runDurableWorkBatch } from '../scheduling-jobs/durable-work'
import { repositoriesOf } from '../shared/repositories'
import { assembleDocumentSource, assembleInputFromIssuance } from './assemble-document-source'
import { documentArtifactFileName } from './document-projection'
import { hydrateDocumentPayload } from './hydrate-document-payload'

export const DOCUMENT_RENDER_KIND = 'document.render'
export const DOCUMENT_PREVIEW_KIND = 'document.preview'

const PERMANENT_FAILURES = new Set<string>([
  DOCUMENT_FAILURES.SOURCE_UNPUBLISHED,
  DOCUMENT_FAILURES.SOURCE_MISSING,
  DOCUMENT_FAILURES.SOURCE_INACCESSIBLE,
  DOCUMENT_FAILURES.TEMPLATE_UNSUPPORTED,
  DOCUMENT_FAILURES.LOCALE_UNSUPPORTED,
  DOCUMENT_FAILURES.ASSET_MISSING,
  DOCUMENT_FAILURES.SOURCE_CHANGED,
  DOCUMENT_FAILURES.INPUT_CONFLICT,
  DOCUMENT_FAILURES.PREVIEW_REQUIRED,
  DOCUMENT_FAILURES.NOT_RETRYABLE,
])

const DOCUMENT_RENDER_ERROR_CODES: Record<string, string> = {
  'document-rendering.invalid-payload': DOCUMENT_FAILURES.INPUT_CONFLICT,
  'document-rendering.template-not-found': DOCUMENT_FAILURES.TEMPLATE_UNSUPPORTED,
  'document-rendering.unavailable': DOCUMENT_FAILURES.RENDER_UNAVAILABLE,
}

function asFailure(error: unknown): DurableWorkFailure {
  if (error instanceof DurableWorkFailure)
    return error
  if (error instanceof BusinessRuleViolationError)
    return new DurableWorkFailure(error.code, PERMANENT_FAILURES.has(error.code))
  if (error && typeof error === 'object' && 'code' in error && typeof error.code === 'string') {
    const mapped = DOCUMENT_RENDER_ERROR_CODES[error.code]
    if (mapped)
      return new DurableWorkFailure(mapped, PERMANENT_FAILURES.has(mapped))
  }
  return new DurableWorkFailure(DOCUMENT_FAILURES.RENDER_UNAVAILABLE)
}

async function markFailed(application: Pick<SchoolApplication, 'forActor'>, work: ClaimedDurableWork, code: string) {
  const base = application.forActor(createSystemActorMetadata({
    systemId: 'document-render',
    schoolId: work.schoolId,
    requestId: work.id,
    reason: 'durable document render failure',
  })).baseService
  const repositories = repositoriesOf(base, ['documentIssuances'])
  await base.atomicExecution.execute(async () => {
    const issuance = await repositories.documentIssuances.findById(work.resourceId)
    if (!issuance || issuance.status === DocumentIssuanceStatus.Ready || issuance.status === DocumentIssuanceStatus.Preview)
      return
    await repositories.documentIssuances.forSchool!(work.schoolId).save(issuance.copyWith({
      status: DocumentIssuanceStatus.Failed,
      failureCode: code,
      updatedAt: new Date(),
    }))
  })
}

async function bindArtifact(application: Pick<SchoolApplication, 'forActor'>, work: ClaimedDurableWork, issuance: DocumentIssuance, attachment: Attachment, preview: boolean) {
  const base = application.forActor(createSystemActorMetadata({
    systemId: 'document-render',
    schoolId: work.schoolId,
    requestId: work.id,
    reason: 'durable document render bind',
  })).baseService
  const repositories = repositoriesOf(base, ['assessmentResults', 'attachments', 'attendance', 'classGroups', 'documentIssuances', 'enrollments', 'guardians', 'incidents', 'payments', 'privateFiles', 'results', 'schools', 'staffMembers', 'studentDisciplinaryActions', 'studentYearAccounts', 'students', 'teacherCorrections', 'teachers'])
  await base.atomicExecution.execute(async () => {
    const current = await repositories.documentIssuances.findById(issuance.id)
    if (!current)
      throw new DurableWorkFailure(DOCUMENT_FAILURES.SOURCE_MISSING, true)
    if (current.status === DocumentIssuanceStatus.Ready || current.status === DocumentIssuanceStatus.Preview || current.status === DocumentIssuanceStatus.Voided || current.status === DocumentIssuanceStatus.Superseded)
      return
    const assembled = await assembleDocumentSource(base, assembleInputFromIssuance(current))
    if (assembled.sourceVersion !== current.sourceVersion)
      throw new BusinessRuleViolationError(DOCUMENT_FAILURES.SOURCE_CHANGED, 'Document source changed before the artifact was bound')
    await validateAttachmentSave(attachment, undefined, repositories)
    const scope = resourceAccessScope(work.schoolId, 'attachments', [{
      target: { kind: 'school' },
      attachmentOwners: [AttachmentOwnerKind.DocumentIssuance],
      attachmentPurposes: [DOCUMENT_ISSUANCE_PURPOSE],
      attachmentIds: [attachment.id],
    }])
    await repositories.attachments.forAccess(scope).save(attachment)
    await repositories.privateFiles.retain({
      schoolId: work.schoolId,
      sourceType: DOCUMENT_ISSUANCE_CAPABILITY,
      sourceId: current.id,
      slot: DOCUMENT_ISSUANCE_PURPOSE,
      attachmentId: attachment.id,
      storageKey: attachment.storageKey,
    })
    await repositories.documentIssuances.forSchool!(work.schoolId).save(current.copyWith({
      status: preview ? DocumentIssuanceStatus.Preview : DocumentIssuanceStatus.Ready,
      artifactAttachmentId: attachment.id,
      artifactSha256: attachment.checksum,
      artifactSize: attachment.sizeBytes,
      failureCode: undefined,
      updatedAt: new Date(),
    }))
    if (!preview && (current.templateKey === 'report-card.v1' || current.templateKey === 'annual-report-card.v1')) {
      const state = await repositories.teacherCorrections.state(work.schoolId, 'report_comments', current.sourceId)
      if (state?.payload['issuanceId'] === current.id && state.payload['snapshot']) {
        await repositories.teacherCorrections.saveState({ ...state, payload: { ...state.payload, visibleSnapshot: state.payload['snapshot'], documentStatus: 'ready' } })
        if (current.replacesIssuanceId) {
          const prior = await repositories.documentIssuances.findById(current.replacesIssuanceId)
          if (prior)
            await repositories.documentIssuances.save(prior.copyWith({ status: DocumentIssuanceStatus.Superseded, replacedByIssuanceId: current.id, updatedAt: new Date() }))
        }
        const result = hydrateReportRevision(state.payload['snapshot'])
        const student = await repositories.students.findById(result.studentId)
        if (student)
          await runWorkflowNotifications(base, REPORT_CARD_PUBLISHED_EVENT_KEY, { result, student, revisionId: current.id })
      }
    }
  }, { lockKeys: [`document-issuance:${issuance.id}`] })
}

async function runDocumentRender(application: Pick<SchoolApplication, 'forActor' | 'durableWork'>, work: ClaimedDurableWork, preview = false) {
  if (work.resourceType !== 'document-issuance')
    throw new DurableWorkFailure('DOCUMENT_WORK_INVALID', true)
  const base = application.forActor(createSystemActorMetadata({
    systemId: 'document-render',
    schoolId: work.schoolId,
    requestId: work.id,
    reason: 'durable document render',
  })).baseService
  const repositories = repositoriesOf(base, ['documentIssuances', 'privateFiles'])
  const issuance = await repositories.documentIssuances.findById(work.resourceId)
  if (!issuance)
    throw new DurableWorkFailure(DOCUMENT_FAILURES.SOURCE_MISSING, true)
  if (issuance.status === DocumentIssuanceStatus.Ready || issuance.status === DocumentIssuanceStatus.Preview)
    return
  if (issuance.status === DocumentIssuanceStatus.Voided || issuance.status === DocumentIssuanceStatus.Superseded)
    throw new DurableWorkFailure(DOCUMENT_FAILURES.NOT_RETRYABLE, true)

  await base.atomicExecution.execute(async () => {
    await base.access.documents.assertIssue({
      templateKey: issuance.templateKey,
      sourceId: issuance.sourceId,
      studentId: issuance.studentId,
      classGroupId: issuance.classGroupId,
      academicYearId: issuance.academicYearId,
    })
    const current = await assembleDocumentSource(base, assembleInputFromIssuance(issuance))
    if (current.sourceVersion !== issuance.sourceVersion)
      throw new BusinessRuleViolationError(DOCUMENT_FAILURES.SOURCE_CHANGED, 'Document source changed while rendering')
    await repositories.documentIssuances.forSchool!(work.schoolId).save(issuance.copyWith({
      status: DocumentIssuanceStatus.Rendering,
      updatedAt: new Date(),
    }))
  }, { lockKeys: [`document-issuance:${issuance.id}`] })

  const renderer = base.documentRenderer
  if (!renderer)
    throw new DurableWorkFailure(DOCUMENT_FAILURES.RENDER_UNAVAILABLE)
  await application.durableWork.renew(work, 300000)
  const hydrated = await hydrateDocumentPayload(base, issuance, { preview })
  let rendered
  try {
    rendered = await renderer.render(hydrated.input)
  }
  catch (error) {
    throw asFailure(error)
  }
  const attachmentId = crypto.randomUUID()
  const fileName = documentArtifactFileName(issuance)
  const storageKey = buildStorageKey({
    schoolId: work.schoolId,
    purpose: issuance.templateKey === 'incident-report.v1' ? 'generated/incident-report' : 'generated/document',
    ownerKind: AttachmentOwnerKind.DocumentIssuance,
    ownerId: issuance.id,
    attachmentId,
    fileName,
  })
  await application.durableWork.renew(work, 60000)
  let put
  try {
    await base.atomicExecution.execute(async () => {
      await repositories.privateFiles.reserve({
        schoolId: work.schoolId,
        storageKey,
        protectedUntil: new Date(Date.now() + 60 * 60 * 1000),
      })
    })
    put = await base.fileStorage.putObject({
      key: storageKey,
      body: rendered.bytes,
      contentType: 'application/pdf',
      metadata: { issuanceId: issuance.id, sha256: rendered.sha256, renderId: rendered.renderId },
    })
  }
  catch {
    throw new DurableWorkFailure(DOCUMENT_FAILURES.STORAGE_UNAVAILABLE)
  }
  const attachment = new Attachment({
    id: attachmentId,
    schoolId: work.schoolId,
    ownerKind: AttachmentOwnerKind.DocumentIssuance,
    ownerId: issuance.id,
    purpose: DOCUMENT_ISSUANCE_PURPOSE,
    fileName,
    storageKey,
    status: AttachmentStatus.Ready,
    checksum: rendered.sha256,
    mimeType: 'application/pdf',
    sizeBytes: put.sizeBytes,
  })
  await bindArtifact(application, work, issuance, attachment, preview)
}

export async function dispatchDocumentRender(application: Pick<SchoolApplication, 'forActor' | 'durableWork'>) {
  try {
    return await runDurableWorkBatch(application.durableWork, {
      [DOCUMENT_RENDER_KIND]: {
        version: 1,
        run: async (work) => {
          try {
            await runDocumentRender(application, work, false)
          }
          catch (error) {
            const failure = asFailure(error)
            await markFailed(application, work, failure.code)
            throw failure
          }
        },
      },
      [DOCUMENT_PREVIEW_KIND]: {
        version: 1,
        run: async (work) => {
          try {
            await runDocumentRender(application, work, true)
          }
          catch (error) {
            const failure = asFailure(error)
            await markFailed(application, work, failure.code)
            throw failure
          }
        },
      },
    }, { leaseMs: 60000 })
  }
  catch (error) {
    if (error instanceof AggregateError)
      throw error
    throw error
  }
}
