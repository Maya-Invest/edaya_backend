import { CalendarEvent, CalendarEventKind, calendarEventSchema } from '@edaya/core'
import { describe, expect, test } from 'bun:test'

describe('CalendarEvent optional time and location fields', () => {
  const sameDayBase = {
    id: 'evt-time-1',
    schoolId: 'sch-1',
    academicYearId: 'yr-1',
    title: 'Parent-Teacher Meeting',
    startDate: new Date('2026-04-12T00:00:00Z'),
    endDate: new Date('2026-04-12T00:00:00Z'),
    kind: CalendarEventKind.Event,
  }

  test('accepts optional startTime, endTime, and location when valid', () => {
    const event = new CalendarEvent({
      ...sameDayBase,
      startTime: '09:00',
      endTime: '11:30',
      location: 'Main Auditorium',
    })
    expect(event.startTime).toBe('09:00')
    expect(event.endTime).toBe('11:30')
    expect(event.location).toBe('Main Auditorium')
  })

  test('accepts startTime without endTime and location alone', () => {
    const withStartOnly = new CalendarEvent({
      ...sameDayBase,
      startTime: '14:00',
    })
    expect(withStartOnly.startTime).toBe('14:00')
    expect(withStartOnly.endTime).toBeUndefined()

    const withLocationOnly = new CalendarEvent({
      ...sameDayBase,
      location: 'Courtyard',
    })
    expect(withLocationOnly.location).toBe('Courtyard')
  })

  test('rejects endTime when startTime is missing', () => {
    const parsed = calendarEventSchema.safeParse({
      ...sameDayBase,
      endTime: '12:00',
    })
    expect(parsed.success).toBe(false)
    expect(() => new CalendarEvent({
      ...sameDayBase,
      endTime: '12:00',
    })).toThrow('startTime is required when endTime is specified')
  })

  test('rejects endTime less than or equal to startTime on a single-day event', () => {
    expect(() => new CalendarEvent({
      ...sameDayBase,
      startTime: '14:00',
      endTime: '14:00',
    })).toThrow('endTime must be after startTime for same-day events')

    expect(() => new CalendarEvent({
      ...sameDayBase,
      startTime: '15:00',
      endTime: '13:30',
    })).toThrow('endTime must be after startTime for same-day events')
  })

  test('allows endTime earlier than startTime across multi-day events', () => {
    const multiDay = new CalendarEvent({
      ...sameDayBase,
      startDate: new Date('2026-04-12T00:00:00Z'),
      endDate: new Date('2026-04-13T00:00:00Z'),
      startTime: '18:00',
      endTime: '10:00',
      location: 'Science Camp',
    })
    expect(multiDay.startTime).toBe('18:00')
    expect(multiDay.endTime).toBe('10:00')
    expect(multiDay.location).toBe('Science Camp')
  })
})
