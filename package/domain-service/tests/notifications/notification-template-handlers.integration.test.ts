import { AcademicPeriod, Announcement, AnnouncementPriority, AnnouncementTarget, AnnouncementTargetKind, ClassGroup, GuardianStudentLink, IncidentInvolvementRole, IncidentKind, MessageDeliveryRecipientKind, SchoolNotificationTemplates, Student, Subject, withShortName } from '@edaya/core'
import { RecordingNotificationGateway } from '@edaya/core/testing'
import { describe, expect, test } from 'bun:test'
import { ANNOUNCEMENT_PUBLISHED_EVENT_KEY, INCIDENT_RECORDED_EVENT_KEY, REPORT_CARD_PUBLISHED_EVENT_KEY } from '../../src/capabilities/notifications'
import { buildDefaultNotificationTemplateDocument } from '../../src/capabilities/notifications/templates/defaults/manifest'
import { createReportCardContext } from '../services/workflows/report-card-workflow-context'

async function createContext() {
  const gateway = new RecordingNotificationGateway()
  const fixture = await createReportCardContext({ notificationGateway: gateway })
  const r = fixture.repositories
  const student = (await r.students.findById('stu1'))!
  await r.students.save(new Student({ ...student.data, firstName: 'Noah', lastName: 'Martin' }))
  const group = (await r.classGroups.findById('cg1'))!
  await r.classGroups.save(new ClassGroup(withShortName({ ...group.data, name: '6ème A' })))
  const period = (await r.academicPeriods.findById('per1'))!
  await r.academicPeriods.save(new AcademicPeriod(withShortName({ ...period.data, name: 'Term 2' })))
  const subject = (await r.subjects.findById('subject-math'))!
  await r.subjects.save(new Subject(withShortName({ ...subject.data, name: 'Mathematics' })))
  await r.schoolNotificationTemplates.save(new SchoolNotificationTemplates({ schoolId: 'sch1', ...await buildDefaultNotificationTemplateDocument() }))
  return { ...fixture, gateway }
}

describe('templated notifications through authorized workflows', () => {
  test('incident notifications render platform wording in the school default language', async () => {
    const { service, repositories, gateway } = await createContext()
    await repositories.schoolNotificationTemplates.save(new SchoolNotificationTemplates({ schoolId: 'sch1', ...await buildDefaultNotificationTemplateDocument(), defaultLocale: 'en' }))
    await service.behaviorWorkflow.recordIncident({ id: 'inc1', schoolId: 'sch1', title: 'Hall incident', description: 'Incident description', date: new Date('2026-05-01'), kind: IncidentKind.MinorInfraction, classGroupId: 'cg1' })
    await service.behaviorWorkflow.addStudentInvolvement({ id: 'inv1', incidentId: 'inc1', studentId: 'stu1', role: IncidentInvolvementRole.Subject })
    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]).toMatchObject({ eventKey: INCIDENT_RECORDED_EVENT_KEY, title: 'Noah Martin — Hall incident', emailSubject: 'Noah Martin — Hall incident', metadata: { locale: 'en' } })
    expect(gateway.enqueued[0]?.body).toStartWith('Minor incident on ')
  })

  test('an account language choice overrides the school default for that recipient', async () => {
    const { service, repositories, gateway } = await createContext()
    const guardian = (await repositories.guardians.findById('gua1'))!
    Object.assign(repositories, { accountNotificationLocales: {
      get: async (subjectIds: readonly string[]) => new Map(subjectIds.filter(id => id === guardian.subjectId).map(id => [id, 'en' as const])),
      set: async () => true,
    } })
    await service.behaviorWorkflow.recordIncident({ id: 'inc2', schoolId: 'sch1', title: 'Retard', description: 'Trois fois', date: new Date('2026-05-01'), kind: IncidentKind.MinorInfraction, classGroupId: 'cg1' })
    await service.behaviorWorkflow.addStudentInvolvement({ id: 'inv2', incidentId: 'inc2', studentId: 'stu1', role: IncidentInvolvementRole.Subject })
    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]?.metadata).toMatchObject({ locale: 'en' })
    expect(gateway.enqueued[0]?.body).toStartWith('Minor incident on ')
  })

  test('recipients without a choice get the French school default', async () => {
    const { service, gateway } = await createContext()
    await service.behaviorWorkflow.recordIncident({ id: 'inc3', schoolId: 'sch1', title: 'Retard', description: 'Trois fois', date: new Date('2026-05-01'), kind: IncidentKind.MinorInfraction, classGroupId: 'cg1' })
    await service.behaviorWorkflow.addStudentInvolvement({ id: 'inv3', incidentId: 'inc3', studentId: 'stu1', role: IncidentInvolvementRole.Subject })
    expect(gateway.enqueued[0]?.metadata).toMatchObject({ locale: 'fr' })
    expect(gateway.enqueued[0]?.body).toStartWith('Incident mineur le ')
  })

  test('announcement publication enqueues one notification per materialized profile delivery', async () => {
    const { service, repositories, gateway } = await createContext()
    await repositories.announcements.save(new Announcement({ id: 'ann1', schoolId: 'sch1', title: 'School closure', content: 'School closed tomorrow due to weather.', priority: AnnouncementPriority.Important }))
    await repositories.announcementTargets.save(new AnnouncementTarget({ id: 'target', announcementId: 'ann1', targetKind: AnnouncementTargetKind.Guardian, targetId: 'gua1' }))
    await service.communicationsWorkflow.publishAnnouncement({ announcementId: 'ann1' })
    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]).toMatchObject({ eventKey: ANNOUNCEMENT_PUBLISHED_EVENT_KEY, announcementId: 'ann1', priority: AnnouncementPriority.Important })
    expect(gateway.enqueued[0]?.body).toContain('School closed tomorrow')
  })

  test('report-card notifications include period and class context', async () => {
    const { service, gateway } = await createContext()
    const draft = await service.assessmentsWorkflow.generateReportCardResult({ id: 'rc1', studentId: 'stu1', periodId: 'per1' })
    await service.assessmentsWorkflow.publishReportCardResult({ id: 'rc1', studentId: 'stu1', periodId: 'per1', reviewedDraftVersion: draft.version, reviewedGradingRevision: draft.gradingPolicyRevision, reviewedReportConfigurationRevision: draft.reportConfigurationRevision })
    expect(gateway.enqueued).toHaveLength(2)
    expect(gateway.enqueued[0]).toMatchObject({ eventKey: REPORT_CARD_PUBLISHED_EVENT_KEY })
    expect(gateway.enqueued[0]?.body).toContain('Term 2')
    expect(gateway.enqueued[0]?.body).toContain('6ème A')
  })

  test('draft marks do not render notifications for guardians', async () => {
    const gateway = new RecordingNotificationGateway()
    const { service, repositories } = await createReportCardContext({ notificationGateway: gateway, marksApproved: false })
    await repositories.assessmentResults.delete('ar1')
    await service.assessmentsWorkflow.recordAssessmentResult({ requestId: 'new-mark', expectedRevision: 0, id: 'res1', studentId: 'stu1', assessmentId: 'ass1', score: 18 })
    expect(gateway.enqueued).toHaveLength(0)
  })

  test('persisted academic-report opt-out suppresses guardian notifications', async () => {
    const { service, repositories, gateway } = await createContext()
    const link = (await repositories.guardianLinks.findById('link'))!
    await repositories.guardianLinks.save(new GuardianStudentLink({ ...link.data, receivesAcademicReports: false }))
    const draft = await service.assessmentsWorkflow.generateReportCardResult({ id: 'rc1', studentId: 'stu1', periodId: 'per1' })
    await service.assessmentsWorkflow.publishReportCardResult({ id: 'rc1', studentId: 'stu1', periodId: 'per1', reviewedDraftVersion: draft.version, reviewedGradingRevision: draft.gradingPolicyRevision, reviewedReportConfigurationRevision: draft.reportConfigurationRevision })
    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]?.recipients).toEqual([{ kind: MessageDeliveryRecipientKind.Student, id: 'stu1', subjectId: 'subject-stu1' }])
    expect(await repositories.messageDeliveries.count({ recipientKind: MessageDeliveryRecipientKind.Guardian })).toBe(0)
  })
})
