export function assessmentData(studentId: string) {
  const assessmentId = 'essay',
    classSubjectId = 'literature-a',
    classGroupId = 'a',
    periodId = 'p1'
  const create = {
    id: assessmentId,
    classSubjectId,
    classGroupId,
    periodId,
    title: ' Essay ',
    kind: 'homework' as const,
    dueAt: '2027-01-16T15:30:00.000Z',
    maxScore: 20,
  }
  const update = { assessmentId, title: 'Essay 1', coefficient: 2 }
  const complete = { assessmentId, completedAt: '2027-01-17T11:00:00.000Z' }
  const key = { assessmentId }
  const mark = {
    requestId: 'initial-score',
    assessmentId,
    expectedRevision: 2,
    expectedGradingRevision: 0,
    id: 'score',
    studentId,
    score: 14,
  }
  const batch = {
    requestId: 'batch-score',
    assessmentId,
    expectedRevision: 3,
    results: [
      {
        id: mark.id,
        studentId,
        score: 15,
        notes: 'Well written',
        status: 'met' as const,
      },
    ],
  }
  const submit = {
    requestId: 'submit-essay',
    assessmentId,
    expectedRevision: 4,
  }
  const change = {
    requestId: 'correct-score',
    assessmentId,
    expectedRevision: 5,
    reason: 'Addition',
    changes: [
      {
        resultId: mark.id,
        proposed: {
          designation: 'scored' as const,
          score: 17,
          notes: 'Well written',
        },
      },
    ],
  }
  const revision = (correctionId: string) => ({
    ...change,
    requestId: 'revise-score',
    correctionId,
    expectedVersion: 0,
    reason: 'Transcription',
    changes: [
      {
        resultId: mark.id,
        proposed: { ...change.changes[0].proposed, score: 16 },
      },
    ],
  })
  const decision = (correctionId: string) => ({
    requestId: 'review-score',
    correctionId,
    expectedVersion: 1,
  })
  const period = { classSubjectId, periodId }
  const list = { ...period, academicYearId: 'y1' }
  return {
    create,
    update,
    complete,
    key,
    mark,
    batch,
    submit,
    change,
    revision,
    decision,
    period,
    list,
  }
}
