export const chapters = [
  {
    id: 'ch-one',
    name: 'Poésie',
    subjectId: 'literature',
    sequenceOrder: 1,
    progressWeight: 3,
  },
  { id: 'ch-two', name: 'Prose', subjectId: 'literature', sequenceOrder: 2 },
]
export const entry = {
  requestId: 'logbook-entry',
  expectedVersion: 0,
  proposal: {
    workflow: 'logbook' as const,
    formatVersion: 2 as const,
    targetId: 'workshop',
    sessionNote: 'Poetry and prose',
    progress: [
      { matterId: 'csm-literature-a-ch-one', completed: true, notes: 'read' },
      { matterId: 'csm-literature-a-ch-two', completed: false },
    ],
  },
}
export const validation = {
  requestId: 'validate',
  lessonSessionIds: ['workshop'],
}
export function lessonDraft() {
  return {
    id: 'workshop',
    schoolId: 'eden',
    classGroupId: 'a',
    classSubjectId: 'literature-a',
    displayLabel: 'Reading',
    startsAt: '2027-01-16T09:00:00.000Z',
    endsAt: '2027-01-16T10:00:00.000Z',
    timetableTeacherIds: ['teacher-id'],
    createdAt: '2026-08-01T00:00:00.000Z',
  }
}
