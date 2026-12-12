// Invoke the unchanged router, session resolution, API application and
// PostgreSQL repositories in process, using the same public keys as Rust.
import router from '../../edaya_backend/apps/api/src/app-router'
import { createRouter } from '../../edaya_backend/apps/api/src/http/create-app'
import { createSessionActorDependency } from '../../edaya_backend/apps/api/src/http/dependencies/session-actor'
import { schoolPolicyDependency } from '../../edaya_backend/apps/api/src/http/dependencies/school-policy'
import { parseEnv } from '../../edaya_backend/apps/api/src/runtime/shared/env/schema'
import { ApiSchoolApplication } from '../../edaya_backend/apps/api/src/lib/school-api/application'
import { verifyIdentityToken } from '../../edaya_backend/apps/api/src/identity/server/verify'
import { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createTestStaffActor } from '../../edaya_backend/package/domain-service/tests/support/test-actor'
import { PostgresCommandJournal } from '../../edaya_backend/package/adaptor-postgres/src/stores/command-journal-store'
import {
  School,
  GradeLevel,
  ClassGroup,
  Teacher,
  TeacherAssignment,
  Guardian,
  AcademicYear,
  AcademicPeriod,
  PlatformUser,
  withShortName,
  noOpNotificationGateway,
  noOpFileStorage,
} from '../../edaya_backend/package/domain-core/src/index'
import { seedSchoolNotificationTemplates } from '../../edaya_backend/package/domain-service/src/capabilities/notifications/templates/seed-school-notification-templates'
export {
  resetServiceTestDatabases,
  closeServiceTestDatabases,
} from '../../edaya_backend/package/domain-service/tests/support/database-pool'
export async function original(
  seed: any,
  operators: any[],
  keys: Parameters<typeof verifyIdentityToken>[1],
) {
  const actor = createTestStaffActor('eden', 'staff-id')
  const fixture = await createCurriculumTestApp(actor, { owner: true })
  const { schoolRepositories: r, app, atomicExecution, durableWork } = fixture
  const dated = (row: any) => ({
    ...row,
    createdAt: new Date(row.createdAt ?? '2025-01-01'),
    ...(row.startDate
      ? { startDate: new Date(row.startDate), endDate: new Date(row.endDate) }
      : {}),
  })
  await r.schools.save(
    new School(
      withShortName({
        ...dated(seed.school),
        ownerSubjectId: actor.subjectId,
        financeCurrency: 'USD',
      }),
    ),
  )
  await seedSchoolNotificationTemplates(r, 'eden')
  for (const op of operators)
    await r.platformUsers.save(
      new PlatformUser({ ...dated(op), updatedAt: new Date(op.updatedAt) }),
    )
  await r.academicYears.save(
    new AcademicYear(withShortName(dated(seed.years[0]))),
  )
  await r.academicPeriods.save(
    new AcademicPeriod(withShortName(dated(seed.periods[0]))),
  )
  await r.gradeLevels.save(new GradeLevel(withShortName(dated(seed.grades[0]))))
  await r.classGroups.save(
    new ClassGroup(withShortName(dated(seed.classes[0]))),
  )
  await r.teachers.save(new Teacher(dated(seed.teachers[0])))
  await r.teacherAssignments.save(
    new TeacherAssignment(dated(seed.assignments[0])),
  )
  await r.guardians.save(new Guardian(dated(seed.guardians[0])))
  for (const { id, schoolId, firstName, lastName } of seed.students) {
    await app.studentWorkflow.registerStudent({
      id,
      schoolId,
      firstName,
      lastName,
      requestId: 'student-' + id,
    })
  }
  const application = new ApiSchoolApplication({
    atomicExecution,
    durableWork,
    repositories: r,
    commandJournal: new PostgresCommandJournal(),
    notificationGateway: noOpNotificationGateway,
    fileStorage: noOpFileStorage,
    accountInvitationsEnabled: false,
  })
  const env = parseEnv({
    RUNTIME: 'in-memory',
    NODE_ENV: 'test',
    PORT: 9999,
    LOG_LEVEL: 'silent',
    DATABASE_URL: 'pglite',
    AUTH_DATABASE_URL: 'pglite:memory',
    API_ORIGIN: keys.issuer,
    LOCAL_FILES_SECRET: 'test-local-files-secret',
    ACCOUNT_INVITATIONS_ENABLED: false,
  })
  const auth = createSessionActorDependency()
  const service = createRouter()
  service.use(async (c, next) => {
    c.env = env
    c.set('schoolApp', application)
    c.set('identityClient', {
      verifyAccessToken: (raw: string) => verifyIdentityToken(raw, keys),
    })
    await auth.resolve(c)
    await schoolPolicyDependency.resolve(c)
    await next()
  })
  service.route('/', router)
  return service
}
