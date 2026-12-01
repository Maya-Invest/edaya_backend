import { z } from 'zod'
import { zodDate } from '../shared/utils'
import { AnnouncementPriority } from './announcement'

const id = z.string().trim().min(1)

/** Edits an announcement's text, priority and expiry; publishing and targeting have their own commands. */
export const updateAnnouncementSchema = z.object({
  announcementId: id,
  title: z.string().trim().min(1).optional(),
  content: z.string().trim().min(1).optional(),
  priority: z.nativeEnum(AnnouncementPriority).optional(),
  expiresAt: zodDate().nullable().optional(),
}).strict()

export const removeAnnouncementSchema = z.object({ announcementId: id }).strict()
export const removeAnnouncementTargetSchema = z.object({ announcementTargetId: id }).strict()

export type UpdateAnnouncementInput = z.input<typeof updateAnnouncementSchema>
export type RemoveAnnouncementInput = z.input<typeof removeAnnouncementSchema>
export type RemoveAnnouncementTargetInput = z.input<typeof removeAnnouncementTargetSchema>
