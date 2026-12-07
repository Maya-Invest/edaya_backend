import { z } from 'zod'
import { zodDate } from '../shared/utils'
import { IncidentKind } from './incident'

const id = z.string().trim().min(1)

/** Edits what happened; status, resolution and the reporter change only through the incident lifecycle commands. */
export const updateIncidentSchema = z.object({
  incidentId: id,
  title: z.string().trim().min(1).optional(),
  description: z.string().trim().min(1).optional(),
  kind: z.nativeEnum(IncidentKind).optional(),
  date: zodDate().optional(),
  lessonSessionId: id.nullable().optional(),
}).strict()

export const removeIncidentSchema = z.object({ incidentId: id }).strict()

/** Removes a sanction from the school's catalogue; actions already applied to pupils keep it. */
export const removeDisciplinaryActionSchema = z.object({ disciplinaryActionId: id }).strict()

export type UpdateIncidentInput = z.input<typeof updateIncidentSchema>
export type RemoveIncidentInput = z.input<typeof removeIncidentSchema>
export type RemoveDisciplinaryActionInput = z.input<typeof removeDisciplinaryActionSchema>
