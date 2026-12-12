export function schoolSetup(schoolId: string, requestId: string) {
  return {
    schoolId,
    requestId,
    school: {
      name: 'Lycée Replay',
      timeZone: 'Africa/Abidjan',
      city: 'Abidjan',
      country: 'CI',
      academicYearLabel: '2026-2027',
      academicYearStart: '2026-09-01',
      academicYearEnd: '2027-07-03',
      periodType: 'trimester' as const,
      periods: [
        { label: 'Trimestre 1', start: '2026-09-01', end: '2026-12-19' },
      ],
    },
    structure: {
      templates: ['ci-college'],
      dataset: { id: 'ci-general-secondary', version: '1.0.0' },
      levels: [
        {
          gradeLevelId: 'ci-college:4EME',
          classCount: 2,
          capacity: 30,
          classNamingMode: 'alphabetical' as const,
        },
      ],
    },
    invites: [{ email: 'marie.nina@example.org', role: 'cpe' }],
  }
}
