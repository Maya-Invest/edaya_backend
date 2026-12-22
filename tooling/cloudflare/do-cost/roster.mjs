// Scale reference data only. Keep the original demo's business history fixed.
export function scaleRoster(s, students, years) {
  if (s.students.length !== 30 || s.years.length !== 1) throw Error('Expected the 30-student demo')
  const guardian = s.profiles.find(p => p.kind === 'guardian')
  const offerings = s.classSubjects.filter(o => o.classGroupId === s.classes[1].id)
  for (let i = 31; i <= students; i++) {
    const studentId = 'student-' + i, guardianId = 'guardian-' + i, subjectId = 'subject-' + i
    const classGroupId = 'roster-' + Math.floor((i - 31) / 30)
    if ((i - 31) % 30 === 0) {
      s.classes.push({ ...s.classes[1], id: classGroupId, name: classGroupId })
      for (const o of offerings)
        s.classSubjects.push({ ...o, id: classGroupId + '-' + o.id, classGroupId })
    }
    s.students.push({ ...s.students[0], id: studentId, lastName: 'Synthetic' + i })
    s.guardians.push({ ...s.guardians[0], id: guardianId, subjectId, email: 'family' + i + '@example.test', phone: undefined })
    s.profiles.push({ ...guardian, actorId: guardianId, subjectId })
    s.links.push({ ...s.links[0], id: 'link-' + i, guardianId, studentId })
    s.enrollments.push({ ...s.enrollments[0], id: 'enrollment-' + i, classGroupId, studentId })
  }
  const classes = [...s.classes], current = [...s.enrollments]
  const subjects = [...s.subjects], courses = [...s.classSubjects]
  for (const e of current) e.enrollmentIndex = years
  for (let y = 1; y < years; y++) {
    const id = 'archive-' + y
    const start = (2026 - y) + '-09-14T00:00:00.000Z'
    const end = (2027 - y) + '-07-09T00:00:00.000Z'
    s.years.push({ ...s.years[0], id, name: id, startDate: start, endDate: end, createdAt: start, status: 'closed' })
    for (const c of classes) s.classes.push({ ...c, id: id + c.id, academicYearId: id, createdAt: start })
    for (const sub of subjects) s.subjects.push({ ...sub, id: id + sub.id, academicYearId: id,
      createdAt: start, reportModuleId: undefined })
    for (const o of courses) s.classSubjects.push({ ...o, id: id + o.id,
      classGroupId: id + o.classGroupId, subjectId: id + o.subjectId })
    for (const e of current) s.enrollments.push({ ...e, id: id + e.id,
      classGroupId: id + e.classGroupId, academicYearId: id, enrollmentIndex: years - y,
      status: 'closed', endedAt: end, enrolledAt: start, createdAt: start, closedBy: 'ci-st8', endReason: 'completed' })
  }
}
