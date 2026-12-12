export const target = {
  id: 'aggregate',
  academicYearId: 'y1',
  schoolId: 'eden',
  name: 'Annual result',
  type: 'other' as const,
  startDate: '2027-06-01T00:00:00.000Z',
  endDate: '2027-07-01T00:00:00.000Z',
}
export const aggregate = {
  id: 'annual',
  periodId: target.id,
  aggregation: {
    source: 'report_cards' as const,
    sourcePeriodIds: ['p1'],
    periodWeightsByPeriodId: { p1: 2 },
  },
}
export const generatedAt = '2026-12-11T10:00:00.000Z'
export const publishedAt = '2026-12-11T13:00:00.000Z'
export const update = {
  id: 'percentage',
  requestId: 'update-scale',
  action: 'metadata' as const,
  expectedRevision: 2,
  metadata: {
    name: 'Points',
    minScore: 0,
    maxScore: 200,
    decimalPlaces: 1,
    roundingMode: 'nearest' as const,
  },
}
export const recalculate = {
  gradeLevelId: 'g0',
  academicYearId: 'y1',
  requestId: 'recalculate',
  expectedScaleRevision: 3,
  expectedRevision: 1,
  confirmed: true,
  scaleId: 'percentage',
}
