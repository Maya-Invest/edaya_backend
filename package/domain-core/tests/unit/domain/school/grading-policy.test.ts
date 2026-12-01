import { calculateGrade, describeGrade, GradeScale, gradingPolicySchema, roundGrade, weightedGrade } from '@edaya/core'
import { describe, expect, test } from 'bun:test'

const scale = {
  id: 'points',
  schoolId: 'school',
  name: 'Points',
  minScore: 0,
  maxScore: 4,
  decimalPlaces: 2,
  intervalConvention: 'continuous' as const,
  ranges: [
    { id: 'fail', letter: 'F', interpretation: 'Insuffisant', minScore: 0, maxScore: 2 },
    { id: 'pass', letter: 'B', interpretation: 'Bien', minScore: 2, maxScore: 3.5 },
    { id: 'excellent', letter: 'A', interpretation: 'Excellent', minScore: 3.5, maxScore: 4 },
  ],
}
const policy = gradingPolicySchema.parse({ academicYearId: 'year', revision: 1, scale })

describe('grading policies', () => {
  test('continuous intervals assign shared boundaries to the upper interval and include the maximum bound', () => {
    const model = new GradeScale(scale)
    expect([0, 1.999, 2, 3.5, 4].map(value => model.findRange(value)?.letter)).toEqual(['F', 'F', 'B', 'A', 'A'])
    expect(model.findRange(4.01)).toBeUndefined()
    expect(() => new GradeScale({ ...scale, ranges: scale.ranges.slice(1) })).toThrow('entire scale')
    expect(() => new GradeScale({ ...scale, ranges: scale.ranges.map((row, index) => index === 1 ? { ...row, minScore: 1.99 } : row) })).toThrow()
  })
  test('normalizes mixed evaluation maxima, keeps full precision and weights scores', () => {
    const a = calculateGrade({ kind: 'numeric', value: 7, maximum: 10 }, policy)
    const b = calculateGrade({ kind: 'numeric', value: 16, maximum: 20 }, policy)
    expect(weightedGrade([{ value: a.value, coefficient: 1 }, { value: b.value, coefficient: 3 }])).toBeCloseTo(3.1)
    expect(calculateGrade({ kind: 'numeric', value: 1, maximum: 3 }, policy).value).toBeCloseTo(4 / 3, 12)
  })
  test('rounds once before matching and truncates at the configured precision', () => {
    expect(describeGrade(3.499, policy).mention.code).toBe('A')
    const truncated = { ...policy, scale: { ...policy.scale, roundingMode: 'truncate' as const } }
    expect(describeGrade(3.499, truncated).reportedValue).toBe(3.49)
    expect(describeGrade(3.499, truncated).mention.code).toBe('B')
    expect(roundGrade(1.005, { decimalPlaces: 2, roundingMode: 'nearest' })).toBe(1.01)
  })
  test('ordinary scale edits retain authored intervals and identifiers', () => {
    expect(new GradeScale({ ...scale, name: 'Renamed' }).ranges).toEqual(new GradeScale(scale).ranges)
  })
  test('rejects a scale whose maximum rounds outside its intervals, while retaining legacy readers', () => {
    const fractional = { ...scale, maxScore: 4.35, decimalPlaces: 1, ranges: scale.ranges.map((range, index) => index === 2 ? { ...range, maxScore: 4.35 } : range) }
    expect(() => new GradeScale(fractional)).toThrow('configured precision')
    expect(new GradeScale({ ...fractional, decimalPlaces: 2 }).maxScore).toBe(4.35)
    expect(new GradeScale({ ...fractional, intervalConvention: 'legacy-closed', ranges: [{ letter: 'A', minScore: 0, maxScore: 4.35 }] }).maxScore).toBe(4.35)
  })
})
