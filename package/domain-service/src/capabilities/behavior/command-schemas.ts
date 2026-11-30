import { disciplinaryActionSchema, incidentSchema, studentDisciplinaryActionSchema, StudentDisciplinaryActionStatus, studentIncidentInvolvementSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'
import { optionalCommandText } from '../shared/command-schemas'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const disciplinaryActionConfigInputSchema = objectFromSchema(disciplinaryActionSchema)
  .omit({ schoolId: true })

export const recordIncidentInputSchema = objectFromSchema(incidentSchema)
  .omit({
    reporterId: true,
    status: true,
    resolutionNotes: true,
    resolvedAt: true,
    resolvedByStaffId: true,
  })

export const addStudentInvolvementInputSchema = objectFromSchema(studentIncidentInvolvementSchema)

export const applyDisciplinaryActionInputSchema = objectFromSchema(studentDisciplinaryActionSchema)
  .omit({
    assignedByStaffId: true,
    status: true,
  })

export const updateStudentDisciplinaryActionStatusInputSchema = z.object({
  studentDisciplinaryActionId: field.id(),
  status: z.nativeEnum(StudentDisciplinaryActionStatus),
  updatedAt: field.optionalDate(),
})

export const resolveIncidentInputSchema = z.object({
  incidentId: field.id(),
  resolutionNotes: optionalCommandText(),
  resolvedAt: field.optionalDate(),
})
