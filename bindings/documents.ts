// Private renderer. Only the school service can call this binding. Fields, assets and the
// document number have been frozen by the school transaction before this presentation step.
import {
  buildAnnualReportCardV1Payload,
  type AnnualReportCardDocumentContext,
} from '../../edaya_backend/package/domain-service/src/capabilities/documents/build-annual-report-card-v1-payload'
import { createDocumentRenderer } from '../../edaya_backend/package/adaptor-docs/src/document-renderer'
import type { PdfRenderer } from '../../edaya_backend/package/adaptor-docs/src/ports/pdf-renderer'
import type { DocumentTemplateKey } from '../../edaya_backend/package/adaptor-docs/src/types'
import {
  buildReportCardV1Payload,
  type ReportCardDocumentContext,
} from '../../edaya_backend/package/domain-service/src/capabilities/documents/build-report-card-v1-payload'
import {
  formatReportAverage,
  formatDocumentMoney,
} from '../../edaya_backend/package/domain-service/src/capabilities/documents/document-format'
import { teacherSignatureDocumentPng } from '../../edaya_backend/package/domain-service/src/capabilities/files/teacher-signature-image'
import { Buffer } from 'node:buffer'
type Signer = { teacherId: string; name: string }
type ReportFields = {
  annual?: {
    periods: AnnualReportCardDocumentContext['periods']
    subjects: Record<string, string>
  }
  result: ReportCardDocumentContext['result']
  schoolEmail?: string
  placeOfBirth?: string
  gender?: string
  nationality?: string
  homeroom: Signer[]
  teachers: Record<string, Signer[]>
  peers: number[]
  periodLabel: string
}
function bytes(uri: string) {
  return Buffer.from(uri.split(',')[1]!, 'base64')
}
function signers(group: Signer[], assets: Record<string, string>) {
  return group
    .map(({ teacherId, name }) => {
      const url = assets['teacher:' + teacherId]
      return {
        teacherId,
        name,
        ...(url
          ? {
              signatureUrl:
                'data:image/png;base64,' +
                Buffer.from(teacherSignatureDocumentPng(bytes(url))).toString(
                  'base64',
                ),
            }
          : {}),
      }
    })
    .sort(
      (a, b) =>
        a.name.localeCompare(b.name) || a.teacherId.localeCompare(b.teacherId),
    )
}
function namesOf(group: Signer[]) {
  return [...new Set(group.map((t) => t.name))].join(', ') || undefined
}
type DocumentInput = {
  document: {
    templateKey: DocumentTemplateKey
    locale: 'en' | 'fr'
    title: string
    number?: string
    createdAt: string
  }
  facts: {
    report?: ReportFields
    logbook?: { payload: Record<string, unknown> }
    transcript?: {
      period: string
      average?: number
      grading?: Parameters<typeof formatReportAverage>[1]
    }[]
    incident?: { at: string; paragraphs: string[]; reporters: Signer[] }
    finance?: {
      currency: string
      at: string
      reference?: string
      payment?: number
      available?: number
      lines: { label: string; dueDay?: string; amount: number }[]
    }
    timeZone: string
    studentName?: string
    schoolName: string
    schoolYear: string
    schoolCity?: string
    schoolAddress?: string
    schoolPhone?: string
    schoolCode?: string
    classLabel?: string
    teacherName?: string
    matricule?: string
    status?: string
    endReason?: string
    endedAt?: string
    birthDate?: string
    date?: string
    names: string[]
    sessions: { startsAt: string; classLabel: string; displayLabel: string }[]
    staffFields?: {
      recipient: string
      date: string
      location: string
      reason: string
    }
  }
  assets: Record<string, string>
}
export function payload({ document: d, facts: f, assets }: DocumentInput) {
  const en = d.locale === 'en',
    locale = en ? 'en-GB' : 'fr-FR'
  const formatter = new Intl.DateTimeFormat(locale, {
    timeZone: f.timeZone,
    year: 'numeric',
    month: 'long',
    day: 'numeric',
  })
  const date = (s?: string) => (s ? formatter.format(new Date(s)) : '—')
  const base = {
    schoolName: f.schoolName,
    schoolYear: f.schoolYear,
    documentTitle: d.title,
    orderNumber: d.number,
    ...Object.fromEntries(
      Object.entries(assets).filter(([key]) => !key.startsWith('teacher:')),
    ),
  }
  const field = (english: string, french: string, value?: string) => ({
    label: en ? english : french,
    value,
  })
  const student = {
    studentName: f.studentName,
    classLabel: f.classLabel,
    matricule: f.matricule,
    schoolCity: f.schoolCity,
    schoolCode: f.schoolCode,
  }
  const names = f.names.slice().sort((a, b) => a.localeCompare(b, locale))
  switch (d.templateKey) {
    case 'logbook.v1':
      return { ...base, ...f.logbook!.payload }
    case 'annual-transcript.v1':
      return {
        ...base,
        photoUrl: undefined,
        studentName: f.studentName,
        classLabel: f.classLabel,
        date: date(d.createdAt),
        columns: en
          ? ['Period', 'Overall average']
          : ['Période', 'Moyenne générale'],
        rows: f.transcript!.map(({ period, average, grading }) => ({
          cells: [
            period,
            average === undefined
              ? '—'
              : formatReportAverage(average, grading, locale) +
                (grading ? ' · ' + grading.mention.code : ''),
          ],
        })),
      }
    case 'incident-report.v1': {
      const record = f.incident!
      return {
        ...base,
        schoolYear: undefined,
        date: date(record.at),
        paragraphs: record.paragraphs.map((text) => ({ text })),
        fields: f.names.map((v) => field('Involved', 'Impliqué', v)),
        ...(record.reporters.length
          ? { reporterTeachers: signers(record.reporters, assets) }
          : {}),
      }
    }
    case 'annual-report-card.v1':
    case 'report-card.v1': {
      const r = f.report!
      const { peers, result } = r
      const format = (x: number) =>
        formatReportAverage(x, result.grading, locale)
      const teachers = new Map(
        Object.entries(r.teachers).map(([key, items]) => [
          key,
          signers(items, assets),
        ]),
      )
      const home = signers(r.homeroom, assets)
      const ctx: ReportCardDocumentContext = {
        result,
        locale,
        periodLabel: r.periodLabel,
        schoolYear: f.schoolYear,
        classLabel: f.classLabel,
        student: {
          fullName: f.studentName!,
          identifier: f.matricule,
          birthDate: f.birthDate ? new Date(f.birthDate) : undefined,
          placeOfBirth: r.placeOfBirth,
          gender: r.gender,
          nationality: r.nationality,
        } as ReportCardDocumentContext['student'],
        school: {
          name: f.schoolName,
          city: f.schoolCity,
        } as ReportCardDocumentContext['school'],
        teachersByClassSubjectId: teachers,
        teacherNameByClassSubjectId: new Map(
          [...teachers].map(([key, entries]) => [key, namesOf(entries) ?? '']),
        ),
        homeroomTeacherName: namesOf(home),
        homeroomTeachers: home,
        classResults: peers.length
          ? {
              classAverage: format(
                peers.reduce((a, b) => a + b, 0) / peers.length,
              ),
              lowestAverage: format(Math.min(...peers)),
              highestAverage: format(Math.max(...peers)),
            }
          : undefined,
      }
      const detail = r.annual
        ? buildAnnualReportCardV1Payload({
            ...ctx,
            subjectIdByClassSubjectId: new Map(
              Object.entries(r.annual.subjects),
            ),
            periods: r.annual.periods.map(({ period, result }) => ({
              period: {
                ...period,
                startDate: new Date(period.startDate),
              } as typeof period,
              result,
            })),
          })
        : buildReportCardV1Payload(ctx)
      return {
        ...base,
        ...detail,
        ...(r.annual
          ? { date: date(String(result.publishedAt)), schoolName: f.schoolName }
          : {}),
        schoolCode: f.schoolCode,
        schoolAddress: f.schoolAddress,
        schoolPhone: f.schoolPhone,
        schoolEmail: r.schoolEmail,
        ...(assets.stampUrl
          ? {
              council: {
                ...detail.council,
                principalStampUrl: assets.stampUrl,
              },
            }
          : {}),
      }
    }
    case 'invoice.v1':
    case 'account-statement.v1':
    case 'payment-reminder.v1':
    case 'receipt.v1':
    case 'settlement-quittance.v1': {
      const { currency, at, payment, reference, available, lines } = f.finance!
      const money = (n: number) => formatDocumentMoney(n, currency, locale)
      const common = { ...base, studentName: f.studentName, date: date(at) }
      if (payment !== undefined) {
        const sentence =
          d.templateKey === 'receipt.v1'
            ? en
              ? `Received ${money(payment)} on ${date(at)}. This receipt does not state that every charge is settled.`
              : `Reçu ${money(payment)} le ${date(at)}. Cette quittance ne déclare pas que toutes les charges sont soldées.`
            : en
              ? 'Settlements below identify allocated obligations. They do not imply that unrelated charges are paid.'
              : "Les imputations ci-dessous identifient les obligations réglées. Elles n'impliquent pas que les autres charges sont soldées."
        return {
          ...common,
          schoolYear: undefined,
          columns: en ? ['Charge', 'Allocated'] : ['Charge', 'Imputé'],
          rows: lines.map((l) => ({ cells: [l.label, money(l.amount)] })),
          paragraphs: [{ text: sentence }],
          notes: reference,
        }
      }
      const notes =
        available === undefined
          ? undefined
          : en
            ? `Available balance: ${money(available)}. An unallocated deposit is not a settlement of every charge.`
            : `Solde disponible : ${money(available)}. Un dépôt non imputé ne solde pas toutes les charges.`
      return {
        ...common,
        columns: en
          ? ['Label', 'Due', 'Remaining']
          : ['Libellé', 'Échéance', 'Reste'],
        rows: lines.map((l) => ({
          cells: [l.label, l.dueDay ?? '—', money(l.amount)],
        })),
        notes,
      }
    }
    case 'convocation.v1': {
      const v = f.staffFields!
      const fields = [
        field('Recipient', 'Destinataire', v.recipient),
        field('Date', 'Date', v.date),
        field('Location', 'Lieu', v.location),
        field('Reason', 'Motif', v.reason),
      ]
      const { photoUrl, ...common } = base
      return {
        ...common,
        studentName: f.studentName,
        fields,
        paragraphs: fields.map(({ label, value }) => ({
          text: label + (en ? ': ' : ' : ') + value,
        })),
      }
    }
    case 'student-id-card.v1':
      return {
        ...base,
        ...student,
        fields: [field('Date of birth', 'Né(e) le', date(f.birthDate))],
      }
    case 'withdrawal-certificate.v1':
    case 'schooling-certificate.v1':
    case 'enrollment-record.v1': {
      const text =
        d.templateKey === 'withdrawal-certificate.v1'
          ? en
            ? `${f.studentName} was withdrawn from ${f.schoolName} on ${date(f.endedAt)}.`
            : `${f.studentName} a été radié(e) de ${f.schoolName} le ${date(f.endedAt)}.`
          : en
            ? `${f.studentName} is enrolled at ${f.schoolName} for ${f.schoolYear}.`
            : `${f.studentName} est scolarisé(e) à ${f.schoolName} pour ${f.schoolYear}.`
      const fields = [
        field('Class', 'Classe', f.classLabel),
        field('Status', 'Statut', f.status),
      ]
      if (f.endReason) fields.push(field('Reason', 'Motif', f.endReason))
      return {
        ...base,
        ...student,
        schoolAddress: f.schoolAddress,
        schoolPhone: f.schoolPhone,
        date: date(d.createdAt),
        paragraphs: [{ text }],
        fields,
      }
    }
    case 'class-roster.v1':
      return {
        ...base,
        classLabel: f.classLabel,
        columns: en ? ['#', 'Student'] : ['N°', 'Élève'],
        rows: names.map((name, i) => ({ cells: [String(i + 1), name] })),
      }
    case 'attendance-sheet.v1':
      return {
        ...base,
        classLabel: f.classLabel,
        date: f.date,
        columns: en
          ? ['Student', 'Present', 'Absent']
          : ['Élève', 'Présent', 'Absent'],
        rows: names.map((n) => ({ cells: [n, '☐', '☐'] })),
      }
    case 'class-timetable.v1':
      return {
        ...base,
        classLabel: f.classLabel,
        columns: en ? ['When', 'Session'] : ['Quand', 'Séance'],
        rows: f.sessions.map((v) => ({
          cells: [date(v.startsAt), v.displayLabel],
        })),
      }
    case 'teacher-timetable.v1':
      return {
        ...base,
        fields: [field('Teacher', 'Enseignant', f.teacherName)],
        columns: en
          ? ['When', 'Class', 'Session']
          : ['Quand', 'Classe', 'Séance'],
        rows: f.sessions.map((v) => ({
          cells: [date(v.startsAt), v.classLabel, v.displayLabel],
        })),
      }
    default:
      throw new Error('Unsupported template')
  }
}
export function documentService(pdfRenderer: PdfRenderer) {
  const service = createDocumentRenderer({ pdfRenderer })
  return async (request: Request) => {
    if (
      request.method !== 'POST' ||
      new URL(request.url).pathname !== '/render'
    )
      return new Response(null, { status: 404 })
    const data = (await request.json()) as DocumentInput
    const { templateKey, locale } = data.document
    const input = JSON.parse(JSON.stringify(payload(data)))
    const signatures = (['stamp', 'signature'] as const).flatMap((slot) => {
      const url = data.assets[slot + 'Url']
      if (!url) return []
      return [
        {
          slot,
          imageBytes: bytes(url),
          position: {
            page: 'last' as const,
            x: slot === 'stamp' ? 72 : 280,
            y: 72,
            width: slot === 'stamp' ? 96 : 120,
          },
        },
      ]
    })
    const result = await service.render({
      templateKey,
      locale,
      payload: input,
      options: {
        paper: 'A4',
        signatures: ['report-card.v1', 'logbook.v1'].includes(templateKey)
          ? signatures
          : undefined,
        orientation:
          templateKey.endsWith('timetable.v1') ||
          templateKey === 'annual-report-card.v1'
            ? 'landscape'
            : 'portrait',
      },
    })
    return new Response(result.bytes, {
      headers: {
        'Content-Type': 'application/pdf',
        'Cache-Control': 'no-store',
      },
    })
  }
}
