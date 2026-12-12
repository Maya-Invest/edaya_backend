export const scope = { gradeLevelId: 'g0', academicYearId: 'y1' }
export const metadata = {
  requestId: 'scale-create',
  id: 'percentage',
  expectedRevision: 0,
  action: 'metadata' as const,
  metadata: {
    name: 'Percent',
    minScore: 0,
    maxScore: 100,
    decimalPlaces: 1,
    roundingMode: 'nearest' as const,
  },
}
export const base = {
  requestId: 'scale-base',
  id: metadata.id,
  expectedRevision: 0,
  action: 'interval' as const,
  interval: {
    id: 'remedial',
    letter: 'F',
    minScore: 0,
    interpretation: 'Review',
  },
}
export const high = {
  ...base,
  requestId: 'scale-pass',
  expectedRevision: 1,
  interval: {
    id: 'passing',
    letter: 'P',
    minScore: 50,
    interpretation: 'Pass',
  },
}
export const apply = {
  ...scope,
  requestId: 'use-scale',
  expectedRevision: 0,
  scaleId: metadata.id,
  expectedScaleRevision: 2,
  confirmed: true,
}
export const retry = { ...scope, requestId: 'resume-work', expectedRevision: 1 }
export const group = {
  ...scope,
  requestId: 'module-create',
  expectedRevision: 0,
  action: 'save' as const,
  module: {
    id: 'languages',
    name: 'Languages',
    order: 1,
    weightingMode: 'explicit' as const,
    explicitWeight: 2,
  },
  assignments: [{ subjectId: 'literature', moduleId: 'languages', order: 1 }],
}
export const threshold = {
  ...scope,
  requestId: 'threshold',
  expectedRevision: 1,
  passThreshold: 50,
}
