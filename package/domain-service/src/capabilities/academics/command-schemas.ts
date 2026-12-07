import { classSubjectProgressSchema, subjectCategorySchema, subjectMatterSchema, subjectSchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

// Preserve explicit clears until the workflow applies them to the existing subject.
export const subjectCommandFields = {
  shortName: subjectSchema.shape.shortName,
  coefficient: subjectSchema.shape.coefficient.innerType(),
  reportModuleId: subjectSchema.shape.reportModuleId.innerType(),
  reportOrder: subjectSchema.shape.reportOrder.removeDefault().optional(),
  expectedReportConfigurationRevision: z.number().int().nonnegative().optional(),
  periodsPerWeek: subjectSchema.shape.periodsPerWeek.innerType(),
  minPeriodSpan: subjectSchema.shape.minPeriodSpan.innerType(),
  maxPeriodSpan: subjectSchema.shape.maxPeriodSpan.innerType(),
  isOptional: z.boolean().optional(),
  color: subjectSchema.shape.color.removeDefault().optional(),
}

export const subjectConfigInputSchema = objectFromSchema(subjectSchema)
  .omit({ schoolId: true })
  .extend({ ...subjectCommandFields, classSubjectIdsByClassGroupId: z.record(field.id(), field.id()).optional(), expectedParticipationRevisions: z.record(z.string(), z.number().int().nonnegative()).optional() })

export const subjectCategoryConfigInputSchema = objectFromSchema(subjectCategorySchema)
  .omit({ schoolId: true })

export const subjectMatterConfigInputSchema = objectFromSchema(subjectMatterSchema)

export const removeSubjectMatterInputSchema = z.object({ subjectMatterId: field.id() })

export const removeSubjectInputSchema = z.object({
  subjectId: field.id(),
})

export const updateSubjectInputSchema = objectFromSchema(subjectSchema)
  .omit({ id: true, schoolId: true, gradeLevelId: true, academicYearId: true, createdAt: true })
  .partial()
  .extend({ ...subjectCommandFields, subjectId: field.id(), expectedParticipationRevisions: z.record(z.string(), z.number().int().nonnegative()).optional() })

export const setClassSubjectOfferedInputSchema = z.object({
  classSubjectId: field.id(),
  isOffered: z.boolean(),
  expectedParticipationRevision: z.number().int().nonnegative(),
})

export const configureClassSubjectTimetableInputSchema = z.object({
  classSubjectId: field.id(),
  periodsPerWeek: z.number().int().positive().nullable().optional(),
  minPeriodSpan: z.number().int().positive().nullable().optional(),
  maxPeriodSpan: z.number().int().positive().nullable().optional(),
})

export const recordLessonSessionProgressInputSchema = objectFromSchema(classSubjectProgressSchema)
  .omit({ recordedByStaffId: true, legacyPercentage: true })
  .extend({ completed: z.boolean() })
  .strict()

export const configureAcademicDisciplineInputSchema = z.object({ id: field.id(), shortName: field.nullableText(), name: field.text(), isActive: z.boolean().optional() })

export const configurePlacementStatusInputSchema = z.object({ id: field.id(), shortName: field.nullableText(), name: field.text(), isActive: z.boolean().optional() })

export const configureStaffRoleInputSchema = z.object({ id: field.id(), shortName: field.nullableText(), name: field.text(), isActive: z.boolean().optional() })

export const upsertStudentAcademicYearProfileInputSchema = z.object({ studentId: field.id(), academicYearId: field.id(), placementStatusId: z.string().nullable().optional(), isRepeating: z.boolean().nullable().optional() })

export const upsertTeacherAcademicYearProfileInputSchema = z.object({ teacherId: field.id(), academicYearId: field.id(), disciplineIds: z.array(field.id()).optional(), declaredHours: z.number().finite().nonnegative().nullable().optional(), hoursPeriod: z.enum(['unspecified', 'week', 'month', 'term', 'academic_year', 'other']).optional(), hoursPeriodLabel: z.string().nullable().optional() })

export const removeStudentAcademicYearProfileInputSchema = z.object({ id: field.id() })

export const removeTeacherAcademicYearProfileInputSchema = z.object({ id: field.id() })
