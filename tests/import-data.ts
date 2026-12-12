import { ImportFormatAdapter } from '../../edaya_backend/package/adaptor-import-format/src/index'
import type { ImportType } from '../../edaya_backend/package/domain-core/src/index'
export const codec = new ImportFormatAdapter()
export const year = 'y1'
export async function file(
  type: ImportType,
  headers: string[],
  rows: (string | number | null | boolean)[][],
  format: 'csv' | 'xlsx' = 'csv',
) {
  const bytes = await codec.serialize({ headers, rows, format })
  return { type, fileName: type + '.' + format, bytes }
}
export async function dataset() {
  return Promise.all([
    file(
      'academic_disciplines',
      ['name', 'short_name'],
      [['Applied arts', 'ART']],
    ),
    file('placement_statuses', ['name', 'short_name'], [['Boarding', 'BOARD']]),
    file(
      'classes',
      ['name', 'grade_id', 'capacity', 'attendance_mode'],
      [['Studio', 'g0', 3, 'daily']],
    ),
    file(
      'students',
      [
        'source_id',
        'identifier',
        'prénom',
        'nom',
        'class_name',
        'placement_status_name',
        'is_repeating',
        'on_existing',
      ],
      [
        [
          'external-id',
          'IMPORT-10',
          'Noémie',
          'Toure',
          'Studio',
          'Boarding',
          'non',
          'M',
        ],
        ['bad', 'IMPORT-11', 'Rejected', 'Mode', null, null, null, 'invalid'],
      ],
      'xlsx',
    ),
    file(
      'guardians',
      ['first_name', 'last_name', 'identifier', 'phone'],
      [['Alain', 'Toure', 'IMPORT-G', '#22501020304']],
    ),
    file(
      'guardian_relationships',
      [
        'guardian_identifier',
        'student_identifier',
        'relationship',
        'is_primary',
      ],
      [['IMPORT-G', 'IMPORT-10', 'parent', 'oui']],
    ),
    file(
      'staff',
      ['identifier', 'first_name', 'last_name', 'phone'],
      [['IMPORT-S', 'Edna', 'Wilson', '+2250001']],
    ),
    file(
      'teachers',
      [
        'first_name',
        'last_name',
        'identifier',
        'discipline_names',
        'declared_hours',
        'hours_period',
      ],
      [['Max', 'Fofana', 'IMPORT-T', 'Applied arts', 8, 'week']],
    ),
    file(
      'teacher_assignments',
      ['teacher_identifier', 'class_name', 'kind'],
      [['IMPORT-T', 'Studio', 'homeroom']],
    ),
    file(
      'billing',
      ['student_identifier', 'catalog_service_id'],
      [['IMPORT-10', 'fees']],
    ),
    file(
      'payments',
      [
        'student_identifier',
        'catalog_service_id',
        'reference',
        'amount',
        'method',
        'payment_date',
      ],
      [['IMPORT-10', 'fees', 'IMPORT-RECEIPT', 100, 'espèces', '2026-09-15']],
    ),
  ])
}
export function compareRows(rows: any[]) {
  return rows
    .map((r) => ({
      type: r.type,
      row: r.source.row,
      mode: r.effectiveMode,
      outcome: r.outcome,
      issues: r.issues.map(({ code, column }: any) => [code, column ?? null]),
      dependencies: new Set(r.dependencies).size,
      values: Object.fromEntries(
        Object.entries(r.values).filter(([k]) => k !== 'row_id'),
      ),
      proposed: Object.fromEntries(
        Object.entries(r.proposed ?? {}).filter(
          ([k, v]) =>
            !k.endsWith('Id') &&
            !k.endsWith('Ids') &&
            k !== 'id' &&
            k !== 'acceptedTerms' &&
            v !== null,
        ),
      ),
      result: Object.fromEntries(
        Object.entries(r.result ?? {}).filter(([k]) => k !== 'targetId'),
      ),
    }))
    .sort((a, b) => a.type.localeCompare(b.type) || a.row - b.row)
}
