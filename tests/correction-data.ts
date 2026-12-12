import { entry } from './logbook-data'
export const propose = {
  requestId: 'request-changes',
  expectedVersion: 2,
  reason: '  Wrong chapter ',
  proposal: {
    ...entry.proposal,
    sessionNote: 'Please read',
    progress: [
      { matterId: entry.proposal.progress[0].matterId, completed: false },
    ],
  },
}
export function revision(id: string) {
  return {
    ...propose,
    requestId: 'revise-book',
    expectedVersion: 0,
    reason: 'Wrong chapter and note',
    correctionId: id,
    proposal: { ...propose.proposal, sessionNote: 'Read the next section' },
  }
}
export const register = {
  kind: 'daily' as const,
  classGroupId: 'a',
  date: '2026-09-07',
}
export function attendanceChange(id: string) {
  return {
    requestId: 'attendance-change',
    reason: 'Mistake',
    expectedVersion: 1,
    proposal: {
      workflow: 'attendance' as const,
      targetId: id,
      status: 'present' as const,
      notes: null,
      teacherExplanation: 'Here',
    },
  }
}
