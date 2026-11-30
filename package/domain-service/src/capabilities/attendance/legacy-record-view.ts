import type { AttendanceRecord } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import { BusinessRuleViolationError } from '@edaya/core'
import { loadInBatches } from '../shared/bounded-reads'
import { repositoriesOf } from '../shared/repositories'

/*
 * Deprecated compatibility for mobile builds released before the attendance-sheet model.
 * Those builds filter attendance records by `lessonSessionId` and read each record's `date` and
 * `lessonSessionId`, which now live on the record's sheet. Remove this file, and its use in the API
 * entity operations, at the clean-up gate in docs/proposals/client-alignment-plan.md.
 */

function lessonSheetIds(value: unknown): unknown {
  if (typeof value === 'string')
    return `lesson:${value}`
  if (value && typeof value === 'object' && !Array.isArray(value)) {
    const condition = value as Record<string, unknown>
    return Object.fromEntries(Object.entries(condition).map(([operator, operand]) => [
      operator,
      typeof operand === 'string' ? `lesson:${operand}` : Array.isArray(operand) ? operand.map(id => `lesson:${id}`) : operand,
    ]))
  }
  return value
}

/** Rewrites a deprecated top-level `lessonSessionId` filter to the lesson's sheet id. */
export function legacyAttendanceRecordFilter<Filter extends Record<string, unknown>>(filter: Filter): Filter {
  if (!('lessonSessionId' in filter))
    return filter
  if ('sheetId' in filter)
    throw new BusinessRuleViolationError('ATTENDANCE_FILTER_CONFLICT', 'Filter attendance records by sheetId or lessonSessionId, not both')
  const { lessonSessionId, ...rest } = filter
  return { ...rest, sheetId: lessonSheetIds(lessonSessionId) } as unknown as Filter
}

export interface LegacyAttendanceRecordView extends Record<string, unknown> {
  /** @deprecated Read the record's sheet. */
  date?: Date
  /** @deprecated Read the record's sheet. */
  lessonSessionId?: string
}

/** Each record's data plus its sheet's `date` and `lessonSessionId`, in the same order. */
export async function withLegacyAttendanceFields(base: BaseSchoolService, records: readonly AttendanceRecord[]): Promise<LegacyAttendanceRecordView[]> {
  const repositories = repositoriesOf(base, ['attendanceSheets'])
  const sheets = new Map((await loadInBatches([...new Set(records.map(record => record.sheetId))], ids => repositories.attendanceSheets.findByIds(ids))).map(sheet => [sheet.id, sheet]))
  return records.map((record) => {
    const sheet = sheets.get(record.sheetId)
    return { ...record.data, ...(sheet ? { date: sheet.date, lessonSessionId: sheet.lessonSessionId } : {}) }
  })
}
