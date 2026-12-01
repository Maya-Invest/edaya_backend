import { AttendanceSheet, attendanceSheetId, AttendanceSheetKind, AttendanceSheetStatus, DomainValidationError } from '@edaya/core'
import { describe, expect, test } from 'bun:test'

describe('AttendanceSheet invariants', () => {
  test('derives a deterministic id from the occurrence', () => {
    expect(attendanceSheetId({ kind: AttendanceSheetKind.Lesson, lessonSessionId: 'lesson-1' })).toBe('lesson:lesson-1')
    expect(attendanceSheetId({ kind: AttendanceSheetKind.Daily, classGroupId: 'class-1', date: new Date('2026-06-01T09:30:00.000Z') })).toBe('daily:class-1:2026-06-01')
  })

  test('accepts a daily sheet whose id matches its class group and day', () => {
    const sheet = new AttendanceSheet({ id: 'daily:class-1:2026-06-01', schoolId: 'school-1', classGroupId: 'class-1', kind: AttendanceSheetKind.Daily, date: new Date('2026-06-01T09:30:00.000Z') })
    expect(sheet.status).toBe(AttendanceSheetStatus.Draft)
    expect(sheet.date.toISOString()).toBe('2026-06-01T00:00:00.000Z')
    expect(sheet.occurrence).toEqual({ kind: AttendanceSheetKind.Daily, classGroupId: 'class-1', date: sheet.date })
  })

  test('rejects mismatched identity, a lesson sheet without a lesson, and an unattributed submission', () => {
    const daily = { schoolId: 'school-1', classGroupId: 'class-1', kind: AttendanceSheetKind.Daily, date: new Date('2026-06-01') }
    expect(() => new AttendanceSheet({ ...daily, id: 'class-1:2026-06-01' })).toThrow(DomainValidationError)
    expect(() => new AttendanceSheet({ id: 'lesson:x', schoolId: 'school-1', classGroupId: 'class-1', kind: AttendanceSheetKind.Lesson, date: new Date('2026-06-01') })).toThrow(DomainValidationError)
    expect(() => new AttendanceSheet({ ...daily, id: 'daily:class-1:2026-06-01', lessonSessionId: 'lesson-1' })).toThrow(DomainValidationError)
    expect(() => new AttendanceSheet({ ...daily, id: 'daily:class-1:2026-06-01', status: AttendanceSheetStatus.Submitted })).toThrow(DomainValidationError)
  })
})
