import type { StudentHealthProfileInput, StudentNoteInput } from '@edaya/core'
import { StudentNoteCategory } from '@edaya/core'
import { DEMO_CI_SCHOOL_ID } from '../../../shared/ids'

export const demoCiStudentHealthProfiles = [
  {
    id: 'ci-hp-s1',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s1',
    bloodType: 'A+',
    allergies: 'Pollen',
    emergencyProtocols: 'Mettre au repos à l\'intérieur en cas de gêne respiratoire et prévenir le tuteur.',
  },
  {
    id: 'ci-hp-s3',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s3',
    bloodType: 'O-',
    allergies: 'Arachides, fruits de mer',
    emergencyProtocols: 'Appeler immédiatement les secours et les parents en cas de réaction allergique.',
  },
  {
    id: 'ci-hp-s11',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s11',
    bloodType: 'B+',
    emergencyProtocols: 'Contacter le tuteur principal en cas d\'urgence.',
  },
] as const satisfies readonly StudentHealthProfileInput[]

export const demoCiStudentNotes = [
  {
    id: 'ci-pn1',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s1',
    authorStaffId: 'ci-st3',
    category: StudentNoteCategory.Progress,
    body: 'Très bonne progression en mathématiques, raisonnement clair.',
    createdAt: '2026-09-16T12:00:00.000Z',
    updatedAt: '2026-09-16T12:00:00.000Z',
  },
  {
    id: 'ci-pn2',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s1',
    authorStaffId: 'ci-st4',
    category: StudentNoteCategory.Work,
    body: 'Travail écrit soigné, à approfondir l\'argumentation.',
    createdAt: '2026-09-15T12:00:00.000Z',
    updatedAt: '2026-09-15T12:00:00.000Z',
  },
  {
    id: 'ci-pn3',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s2',
    authorStaffId: 'ci-st3',
    category: StudentNoteCategory.Behavior,
    body: 'Bavardages réguliers en classe, vigilance demandée.',
    createdAt: '2026-09-15T12:00:00.000Z',
    updatedAt: '2026-09-15T12:00:00.000Z',
  },
  {
    id: 'ci-pn4',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s3',
    authorStaffId: 'ci-st7',
    category: StudentNoteCategory.Progress,
    body: 'Compréhension solide en histoire-géographie, bon esprit de synthèse.',
    createdAt: '2026-09-17T12:00:00.000Z',
    updatedAt: '2026-09-17T12:00:00.000Z',
  },
  {
    id: 'ci-pn5',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s11',
    authorStaffId: 'ci-st3',
    category: StudentNoteCategory.Encouragement,
    body: 'Excellente adaptation en 5ème, participation active.',
    createdAt: '2026-09-14T12:00:00.000Z',
    updatedAt: '2026-09-14T12:00:00.000Z',
  },
  {
    id: 'ci-pn6',
    schoolId: DEMO_CI_SCHOOL_ID,
    studentId: 'ci-s28',
    authorStaffId: 'ci-st5',
    category: StudentNoteCategory.Work,
    body: 'Devoirs rendus en retard à deux reprises ce trimestre.',
    createdAt: '2026-09-16T12:00:00.000Z',
    updatedAt: '2026-09-16T12:00:00.000Z',
  },
] as const satisfies readonly StudentNoteInput[]
