import type { SeedApplication } from '../../../support/types'
import type { StudentSupportSeedPort } from '../port'
import { createInProcessSeedService } from '../../../support/in-process-seed-service'
import { withSeedPortError } from '../../../support/seed-port-error'

export function createInProcessStudentSupportSeedPort(
  application: SeedApplication,
): StudentSupportSeedPort {
  const service = createInProcessSeedService(application, 'dev-student-support-seed')

  return {
    upsertStudentHealthProfile: record =>
      withSeedPortError('studentSupport.upsertStudentHealthProfile', async () => {
        await service.studentWorkflow.upsertStudentHealthProfile({
          ...record,
          bloodType: record.bloodType as Parameters<typeof service.studentWorkflow.upsertStudentHealthProfile>[0]['bloodType'],
        })
      }),
    createStudentNote: record => withSeedPortError('studentSupport.createStudentNote', async () => {
      await service.studentWorkflow.createStudentNote({
        ...record,
        createdAt: new Date(record.createdAt),
      })
    }),
  }
}
