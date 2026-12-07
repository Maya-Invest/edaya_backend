import type { AttachmentOwnerKind } from '@edaya/core'

export interface AttachmentSeedRecord {
  id: string
  schoolId: string
  ownerKind: AttachmentOwnerKind
  ownerId: string
  fileName: string
  fileUrl: string
  mimeType?: string
  sizeBytes?: number
  uploadedById?: string
  createdAt: string
  body: Uint8Array
  /** For attachments on an attendance record: the mark's lesson and pupil, so adapters can find the record's real id. */
  attendanceMark?: { lessonSessionId: string, studentId: string }
}

export interface AttachmentsSeedPort {
  saveAttachment: (record: AttachmentSeedRecord) => Promise<void>
}
