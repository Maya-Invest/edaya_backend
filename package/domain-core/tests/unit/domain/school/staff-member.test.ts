import { StaffMember } from '@edaya/core'
import { describe, expect, test } from 'bun:test'

describe('StaffMember entity', () => {
  const baseArgs = {
    id: 'staff1',
    schoolId: 'sch1',
    firstName: 'Jane',
    lastName: 'Doe',
  }

  test('instantiates successfully with valid inputs', () => {
    const staff = new StaffMember({
      ...baseArgs,
      email: 'jane@example.com',
      isActive: false,
    })

    expect(staff.id).toBe('staff1')
    expect(staff.firstName).toBe('Jane')
    expect(staff.lastName).toBe('Doe')
    expect(staff.fullName).toBe('Jane Doe')
    expect(staff.email).toBe('jane@example.com')
    expect(staff.isActive).toBe(false)
    expect(staff.createdAt).toBeInstanceOf(Date)
  })

  test('defaults staff to active', () => {
    const staff = new StaffMember({
      ...baseArgs,
    })
    expect(staff.isActive).toBe(true)
  })

  test('throws error if required text fields are blank', () => {
    expect(() => {
      new StaffMember({ ...baseArgs, firstName: '' })
    }).toThrow('firstName')
  })

  test('service accounts require serviceId and reject subjectId', () => {
    expect(() => new StaffMember({
      ...baseArgs,
      accountKind: 'service',
      serviceId: 'seeding',
    })).not.toThrow()

    expect(() => new StaffMember({
      ...baseArgs,
      accountKind: 'service',
    })).toThrow('serviceId')

    expect(() => new StaffMember({
      ...baseArgs,
      accountKind: 'service',
      serviceId: 'seeding',
      subjectId: 'subject-1',
    })).toThrow('subjectId')
  })

  test('human staff cannot carry serviceId or serviceElevated', () => {
    expect(() => new StaffMember({
      ...baseArgs,
      serviceId: 'seeding',
    })).toThrow('serviceId')

    expect(() => new StaffMember({
      ...baseArgs,
      serviceElevated: true,
    })).toThrow('serviceElevated')
  })

  test('accepts built-in and custom profileRole values and rejects blank or overlong values', () => {
    const builtin = new StaffMember({
      ...baseArgs,
      profileRole: 'secretary',
    })
    expect(builtin.profileRole).toBe('secretary')

    const custom = new StaffMember({
      ...baseArgs,
      profileRole: 'Responsable cantine',
    })
    expect(custom.profileRole).toBe('Responsable cantine')

    expect(() => new StaffMember({
      ...baseArgs,
      profileRole: '   ',
    })).toThrow()

    expect(() => new StaffMember({
      ...baseArgs,
      profileRole: 'x'.repeat(81),
    })).toThrow()
  })
})
