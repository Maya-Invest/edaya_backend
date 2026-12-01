import type { SchoolRepositories } from '../../ports/school-repositories'

/** What reconciling a pupil's subject participation reads and rewrites: placements, offerings, and the marks and attendance that depend on them. */
export type SubjectParticipationRepositories = Pick<SchoolRepositories, 'academicPeriods' | 'academicYears' | 'assessmentDependencies' | 'assessmentResults' | 'assessments' | 'attendance' | 'attendanceSheets' | 'classGroups' | 'classSubjects' | 'enrollments' | 'lessonSessions' | 'results' | 'schools' | 'students' | 'subjectEnrollments' | 'subjects'>
