import type {
  AttendanceClassDailySeedInput,
  AttendanceLessonSessionSeedInput,
  AttendanceSeedPort,
  AttendanceSeedRecord,
} from './port'
import { demoCiDataset } from '@edaya/fixtures'
import { resolveExpectedCounts } from '@edaya/fixtures/meta/fixture-counts'
import { describe, expect, test } from 'bun:test'
import { seedDevAttendance } from './workflow'

function createAttendanceSeedPortStub() {
  const lessonSessions: AttendanceLessonSessionSeedInput[] = []
  const records: AttendanceSeedRecord[] = []
  const dailyDays: AttendanceClassDailySeedInput[] = []
  const pending: Array<{ id: string, fallbackReason: string }> = []
  const port: AttendanceSeedPort = {
    ensureLessonSession: async (input) => {
      lessonSessions.push(input)
      return { lessonSessionId: `${input.scheduleId}:${input.date}` }
    },
    recordLessonCall: async (_lessonSessionId, marks) => {
      records.push(...marks)
    },
    recordClassDailyAttendance: async (input) => {
      dailyDays.push(input)
    },
    markJustificationPending: async (mark, fallbackReason) => {
      pending.push({ id: mark.recordId, fallbackReason })
    },
  }
  return { port, lessonSessions, records, dailyDays, pending }
}

describe('attendance seed port workflow', () => {
  test('seeds demo-ci daily roll-call days for 6ème 1 and 6ème 2', async () => {
    const dailyAttendanceDays = demoCiDataset.extensions?.dailyAttendanceDays
    if (!dailyAttendanceDays) {
      throw new Error('demoCiDataset must include dailyAttendanceDays extension')
    }

    const { port, dailyDays } = createAttendanceSeedPortStub()
    const count = await seedDevAttendance(port, demoCiDataset)
    const expectedAttendance = resolveExpectedCounts(demoCiDataset).attendance

    expect(dailyDays).toHaveLength(6)
    expect(dailyDays.filter(day => day.classGroupId === 'ci-6a')).toHaveLength(3)
    expect(dailyDays.filter(day => day.classGroupId === 'ci-6b')).toHaveLength(3)
    expect(count).toBe(expectedAttendance ?? 0)
  })
})
