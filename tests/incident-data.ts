export function incidentData(studentId: string) {
  const incidentId = 'school-case'
  const incident = {
    id: incidentId,
    schoolId: 'eden',
    classGroupId: 'a',
    lessonSessionId: 'lesson-1',
    title: ' Book ',
    description: 'Classroom',
    kind: 'positive' as const,
    date: '2026-11-10T09:15:00.000Z',
  }
  const link = {
    id: 'participation',
    incidentId,
    studentId,
    role: 'subject' as const,
    notes: 'reader',
  }
  const proposal = {
    workflow: 'discipline' as const,
    targetId: incidentId,
    title: 'Reading',
    description: 'Classroom',
    kind: 'positive' as const,
    studentIds: [studentId],
  }
  const edit = { requestId: 'edit-incident', expectedVersion: 0, proposal }
  const follow = { requestId: 'follow', incidentId, text: ' More information ' }
  const takeover = { requestId: 'takeover', incidentId }
  const action = { id: 'award', name: 'Reading prize', kind: 'reward' as const }
  const sanction = {
    id: 'won',
    studentId,
    disciplinaryActionId: action.id,
    notes: 'Very good',
  }
  const outcome = {
    incidentId,
    involvedStudents: [{ id: link.id, studentId, role: link.role }],
    sanctions: [sanction],
    resolutionNotes: 'Documented',
  }
  return {
    incident,
    incidentId,
    link,
    edit,
    follow,
    takeover,
    action,
    sanction,
    outcome,
  }
}
