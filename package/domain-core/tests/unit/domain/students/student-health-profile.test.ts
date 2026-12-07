import { StudentHealthProfile } from '@edaya/core'
import { describe, expect, test } from 'bun:test'

describe('StudentHealthProfile entity', () => {
  const baseArgs = {
    id: 'shp1',
    schoolId: 'sch1',
    studentId: 'stu1',
  }

  test('instantiates successfully with valid inputs', () => {
    const profile = new StudentHealthProfile({
      ...baseArgs,
      bloodType: 'O+',
      allergies: 'Peanuts',
      emergencyProtocols: 'Call emergency services and contact primary guardian immediately.',
    })

    expect(profile.id).toBe('shp1')
    expect(profile.schoolId).toBe('sch1')
    expect(profile.studentId).toBe('stu1')
    expect(profile.bloodType).toBe('O+')
    expect(profile.allergies).toBe('Peanuts')
    expect(profile.emergencyProtocols).toBe('Call emergency services and contact primary guardian immediately.')
    expect(profile.createdAt).toBeInstanceOf(Date)
    expect(profile.updatedAt).toBeInstanceOf(Date)
  })

  test('throws error if updatedAt is before createdAt', () => {
    expect(() => {
      new StudentHealthProfile({
        ...baseArgs,
        createdAt: new Date('2026-09-02T00:00:00Z'),
        updatedAt: new Date('2026-09-01T00:00:00Z'),
      })
    }).toThrow('updatedAt must not be before createdAt')
  })
})
