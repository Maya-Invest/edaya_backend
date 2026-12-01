import { z } from 'zod'
import { GradeScale, gradeScaleSchema } from './grade-scale'

export const originalGradeEntrySchema = z.object({
  kind: z.literal('numeric'),
  value: z.number().finite().nonnegative(),
  maximum: z.number().finite().positive(),
})
export type OriginalGradeEntry = z.infer<typeof originalGradeEntrySchema>

/** A snapshot belongs to one level/year. Editing a reusable scale never changes it. */
export const gradingPolicySchema = z.object({
  academicYearId: z.string().min(1),
  revision: z.number().int().positive(),
  scale: gradeScaleSchema.transform(scale => ({ ...scale, ranges: [...scale.ranges] })),
  status: z.enum(['updating', 'completed', 'failed']).default('updating'),
  workId: z.string().optional(),
  failureCode: z.string().optional(),
  /** Durable cursor; one transaction processes at most one bounded page. */
  cursor: z.object({ phase: z.enum(['marks', 'reports', 'annual', 'rankings', 'done']), classId: z.string().default(''), assessmentId: z.string().default(''), afterId: z.string().default('') }).optional(),
}).superRefine((policy, ctx) => {
  if (!policy.scale.ranges.length || policy.scale.intervalConvention !== 'continuous')
    ctx.addIssue({ code: z.ZodIssueCode.custom, path: ['scale'], message: 'Apply a scale with complete continuous intervals' })
  if (policy.scale.minScore !== 0 || policy.scale.maxScore <= 0)
    ctx.addIssue({ code: z.ZodIssueCode.custom, path: ['scale'], message: 'An aggregation scale must start at zero and have a positive maximum' })
})
export type GradingPolicy = z.infer<typeof gradingPolicySchema>
export type GradingPolicyInput = z.input<typeof gradingPolicySchema>

export function currentGradingPolicy(policies: readonly GradingPolicy[], academicYearId: string): GradingPolicy | undefined {
  return policies.filter(policy => policy.academicYearId === academicYearId).reduce<GradingPolicy | undefined>((current, policy) => !current || policy.revision > current.revision ? policy : current, undefined)
}

export const calculatedGradeSchema = z.object({
  policyRevision: z.number().int().positive(),
  scaleId: z.string(),
  scaleRevision: z.number().int().nonnegative(),
  maximum: z.number().finite().positive(),
  decimalPlaces: z.number().int().min(0).max(3).default(2),
  roundingMode: z.enum(['nearest', 'truncate']).default('nearest'),
  value: z.number().finite().nonnegative(),
  reportedValue: z.number().finite().nonnegative(),
  mention: z.object({ id: z.string(), code: z.string(), label: z.string() }),
})
export type CalculatedGrade = z.infer<typeof calculatedGradeSchema>

export function roundGrade(value: number, scale: Pick<GradingPolicy['scale'], 'decimalPlaces' | 'roundingMode'>): number {
  const factor = 10 ** scale.decimalPlaces
  const scaled = value * factor
  // Compensate only for binary representation at an exact decimal boundary.
  const epsilon = Number.EPSILON * Math.max(1, Math.abs(scaled)) * 4
  return (scale.roundingMode === 'truncate' ? Math.trunc(scaled + epsilon) : Math.round(scaled + epsilon)) / factor
}

export function describeGrade(value: number, policy: GradingPolicy): CalculatedGrade {
  const reportedValue = roundGrade(value, policy.scale)
  const range = new GradeScale(policy.scale).findRange(reportedValue)
  if (!range?.id)
    throw new Error('GRADING_VALUE_OUTSIDE_SCALE')
  return {
    policyRevision: policy.revision,
    scaleId: policy.scale.id,
    scaleRevision: policy.scale.revision,
    decimalPlaces: policy.scale.decimalPlaces,
    roundingMode: policy.scale.roundingMode,
    maximum: policy.scale.maxScore,
    value,
    reportedValue,
    mention: { id: range.id, code: range.letter, label: range.interpretation ?? range.letter },
  }
}

export function calculateGrade(entry: OriginalGradeEntry, policy: GradingPolicy): CalculatedGrade {
  return describeGrade(entry.value / entry.maximum * policy.scale.maxScore, policy)
}

export function weightedGrade(values: readonly { value: number, coefficient: number }[]): number | undefined {
  const weight = values.reduce((sum, row) => sum + row.coefficient, 0)
  return weight > 0 ? values.reduce((sum, row) => sum + row.value * row.coefficient, 0) / weight : undefined
}
