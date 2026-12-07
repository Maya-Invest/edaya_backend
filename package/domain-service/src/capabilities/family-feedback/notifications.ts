import type { FamilyFeedbackCampaign, FamilyFeedbackSlot, FamilyFeedbackTarget, NotificationRecipient } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { DeliverNotificationDeps } from '../notifications/delivery/deliver-notification'
import {
  MessageDeliveryRecipientKind,
  Permission,
} from '@edaya/core'
import { cancelNotificationDeliveries } from '../notifications/delivery/deliver-notification'
import { enqueueTemplatedNotification } from '../notifications/templates/enqueue-templated-notification'
import { formatNotificationDate, labelSchoolFallback } from '../notifications/templates/format-notification-variables'
import { loadInBatches } from '../shared/bounded-reads'
import { accessRepositoriesOf, repositoriesOf } from '../shared/repositories'

export function familyFeedbackOpenedSourceKey(campaignId: string): string {
  return `family_feedback.opened:${campaignId}`
}

export function familyFeedbackReminderSourceKey(campaignId: string, kind: 'mid' | 'final'): string {
  return `family_feedback.reminder:${campaignId}:${kind}`
}

export function familyFeedbackPublishedSourceKey(campaignId: string): string {
  return `family_feedback.published:${campaignId}`
}

export function familyFeedbackPurgeSourceKey(campaignId: string): string {
  return `family_feedback.purge_reminder:${campaignId}`
}

export async function cancelFamilyFeedbackCampaignNotifications(
  base: BaseSchoolService,
  campaign: Pick<FamilyFeedbackCampaign, 'id'>,
): Promise<void> {
  const baseRepositories = accessRepositoriesOf(base, ['accountNotificationLocales'])
  const deps: DeliverNotificationDeps = { notificationGateway: base.notificationGateway, repositories: baseRepositories }
  const schoolId = base.actor.schoolId
  await cancelNotificationDeliveries(deps, schoolId, familyFeedbackOpenedSourceKey(campaign.id))
  await cancelNotificationDeliveries(deps, schoolId, familyFeedbackReminderSourceKey(campaign.id, 'mid'))
  await cancelNotificationDeliveries(deps, schoolId, familyFeedbackReminderSourceKey(campaign.id, 'final'))
}

async function resolveSchoolName(base: BaseSchoolService, schoolId: string): Promise<string> {
  return (await resolveSchool(base, schoolId)).schoolName
}

async function resolveSchool(base: BaseSchoolService, schoolId: string): Promise<{ schoolName: string, timeZone: string }> {
  const repositories = repositoriesOf(base, ['schools'])
  const school = await repositories.schools.findById(schoolId)
  return { schoolName: school?.name ?? labelSchoolFallback(), timeZone: school?.timeZone ?? 'UTC' }
}

/** A campaign date in the recipient's language, in the school's time zone; empty when the campaign has none. */
function campaignDateLabel(date: Date | undefined, timeZone: string, locale: NotificationLocale): string {
  return date ? formatNotificationDate(date, timeZone, locale) : ''
}

/**
 * Resolve distinct active-access guardians linked to students with open slots in a campaign,
 * along with the exact count of open slots belonging to their linked student(s).
 */
async function resolveGuardianSlotCounts(
  base: BaseSchoolService,
  schoolId: string,
  slots: readonly FamilyFeedbackSlot[],
): Promise<Array<{ recipient: NotificationRecipient, slotCount: number }>> {
  const repositories = repositoriesOf(base, ['guardianLinks', 'guardians'])
  const openSlots = slots.filter(slot => !slot.isCompleted)
  if (!openSlots.length)
    return []

  const slotCountByStudent = new Map<string, number>()
  for (const slot of openSlots) {
    slotCountByStudent.set(slot.studentId, (slotCountByStudent.get(slot.studentId) ?? 0) + 1)
  }
  const studentIds = [...slotCountByStudent.keys()]
  const links = await loadInBatches(
    studentIds,
    ids => repositories.guardianLinks.forSchool!(schoolId).list({ studentId: { $in: ids } }),
  )
  if (!links.length)
    return []

  const guardianIds = [...new Set(links.map(link => link.guardianId))]
  const guardians = await loadInBatches(
    guardianIds,
    ids => repositories.guardians.forSchool!(schoolId).findByIds(ids),
  )
  const accessibleGuardians = new Map(
    guardians
      .filter(guardian => guardian.schoolId === schoolId && guardian.hasAccess && Boolean(guardian.subjectId))
      .map(guardian => [guardian.id, guardian]),
  )

  // Deduplicate student links per guardian so duplicate links don't double count slots.
  const studentsByGuardian = new Map<string, Set<string>>()
  for (const link of links) {
    if (!accessibleGuardians.has(link.guardianId))
      continue
    let set = studentsByGuardian.get(link.guardianId)
    if (!set) {
      set = new Set<string>()
      studentsByGuardian.set(link.guardianId, set)
    }
    set.add(link.studentId)
  }

  const results: Array<{ recipient: NotificationRecipient, slotCount: number }> = []
  for (const [guardianId, linkedStudents] of studentsByGuardian) {
    const guardian = accessibleGuardians.get(guardianId)
    if (!guardian?.subjectId)
      continue
    let slotCount = 0
    for (const studentId of linkedStudents) {
      slotCount += slotCountByStudent.get(studentId) ?? 0
    }
    if (slotCount <= 0)
      continue
    results.push({
      recipient: {
        kind: MessageDeliveryRecipientKind.Guardian,
        id: guardian.id,
        subjectId: guardian.subjectId,
      },
      slotCount,
    })
  }
  return results
}

export async function notifyFamilyFeedbackOpened(
  base: BaseSchoolService,
  campaign: FamilyFeedbackCampaign,
  slots: readonly FamilyFeedbackSlot[],
): Promise<void> {
  const entries = await resolveGuardianSlotCounts(base, campaign.schoolId, slots)
  if (!entries.length)
    return
  const { schoolName, timeZone } = await resolveSchool(base, campaign.schoolId)
  const idempotencyKey = familyFeedbackOpenedSourceKey(campaign.id)
  for (const { recipient, slotCount } of entries) {
    await enqueueTemplatedNotification(base, {
      idempotencyKey,
      schoolId: campaign.schoolId,
      kind: 'event',
      eventKey: 'family_feedback.opened',
      templateKey: 'family_feedback.opened',
      recipients: [recipient],
      variables: locale => ({
        schoolName,
        campaignTitle: campaign.title,
        closesAtLabel: campaignDateLabel(campaign.closesAt, timeZone, locale),
        targetCount: String(slotCount),
        feedbackUrl: '{{feedbackUrl}}',
      }),
      metadata: {
        route: '/inbox/avis',
        campaignId: campaign.id,
      },
    })
  }
}

export async function notifyFamilyFeedbackReminder(
  base: BaseSchoolService,
  campaign: FamilyFeedbackCampaign,
  openSlots: readonly FamilyFeedbackSlot[],
  kind: 'mid' | 'final',
): Promise<void> {
  const entries = await resolveGuardianSlotCounts(base, campaign.schoolId, openSlots)
  if (!entries.length)
    return
  const { schoolName, timeZone } = await resolveSchool(base, campaign.schoolId)
  const idempotencyKey = familyFeedbackReminderSourceKey(campaign.id, kind)
  for (const { recipient, slotCount } of entries) {
    await enqueueTemplatedNotification(base, {
      idempotencyKey,
      schoolId: campaign.schoolId,
      kind: 'job',
      eventKey: 'family_feedback.reminder',
      templateKey: 'family_feedback.reminder',
      recipients: [recipient],
      variables: locale => ({
        schoolName,
        campaignTitle: campaign.title,
        closesAtLabel: campaignDateLabel(campaign.closesAt, timeZone, locale),
        pendingCount: String(slotCount),
        feedbackUrl: '{{feedbackUrl}}',
      }),
      metadata: {
        route: '/inbox/avis',
        campaignId: campaign.id,
        reminderKind: kind,
      },
    })
  }
}

export async function notifyFamilyFeedbackPublished(
  base: BaseSchoolService,
  campaign: FamilyFeedbackCampaign,
  targets: readonly FamilyFeedbackTarget[],
): Promise<void> {
  const repositories = repositoriesOf(base, ['teachers'])
  if (!targets.length)
    return
  const targetCountByTeacher = new Map<string, number>()
  for (const target of targets) {
    targetCountByTeacher.set(target.teacherId, (targetCountByTeacher.get(target.teacherId) ?? 0) + 1)
  }
  const teachers = await loadInBatches(
    [...targetCountByTeacher.keys()],
    ids => repositories.teachers.forSchool!(campaign.schoolId).findByIds(ids),
  )
  const schoolName = await resolveSchoolName(base, campaign.schoolId)
  const idempotencyKey = familyFeedbackPublishedSourceKey(campaign.id)
  for (const teacher of teachers) {
    if (!teacher.isActive || !teacher.subjectId || teacher.schoolId !== campaign.schoolId)
      continue
    const targetCount = targetCountByTeacher.get(teacher.id) ?? 0
    if (targetCount <= 0)
      continue
    await enqueueTemplatedNotification(base, {
      idempotencyKey,
      schoolId: campaign.schoolId,
      kind: 'event',
      eventKey: 'family_feedback.published',
      templateKey: 'family_feedback.published',
      recipients: [{ kind: MessageDeliveryRecipientKind.Teacher, id: teacher.id, subjectId: teacher.subjectId }],
      variables: {
        schoolName,
        campaignTitle: campaign.title,
        targetCount: String(targetCount),
      },
      metadata: {
        route: '/evaluations/avis',
        campaignId: campaign.id,
        teacherId: teacher.id,
      },
    })
  }
}

export async function notifyFamilyFeedbackPurgeWarning(
  base: BaseSchoolService,
  campaign: FamilyFeedbackCampaign,
  purgeAt: Date,
  staffIds: readonly string[],
): Promise<void> {
  const repositories = repositoriesOf(base, ['staffMembers'])
  const recipients: NotificationRecipient[] = []
  const staffMembers = await loadInBatches(
    staffIds,
    ids => repositories.staffMembers.forSchool!(campaign.schoolId).findByIds(ids),
  )
  for (const staff of staffMembers) {
    if (!staff.isActive || staff.accountKind !== 'human' || !staff.subjectId || staff.schoolId !== campaign.schoolId)
      continue
    recipients.push({ kind: MessageDeliveryRecipientKind.Staff, id: staff.id, subjectId: staff.subjectId })
  }
  if (!recipients.length)
    return
  const { schoolName, timeZone } = await resolveSchool(base, campaign.schoolId)
  await enqueueTemplatedNotification(base, {
    idempotencyKey: familyFeedbackPurgeSourceKey(campaign.id),
    schoolId: campaign.schoolId,
    kind: 'job',
    eventKey: 'family_feedback.purge_reminder',
    templateKey: 'family_feedback.purge_reminder',
    recipients,
    variables: locale => ({
      schoolName,
      campaignTitle: campaign.title,
      purgeAtLabel: campaignDateLabel(purgeAt, timeZone, locale),
    }),
    metadata: {
      campaignId: campaign.id,
    },
  })
}

export async function staffIdsWithCampaignManage(
  base: BaseSchoolService,
  academicYearId: string,
): Promise<string[]> {
  const repositories = repositoriesOf(base, ['schools', 'staffMembers', 'staffPermissionAssignments'])
  const grants = await repositories.staffPermissionAssignments.forSchool!(base.actor.schoolId).list({
    permission: Permission.FAMILY_FEEDBACK_CAMPAIGN_MANAGE,
    academicYearId,
  })
  const ids = new Set(grants.map(grant => grant.staffId))
  const school = await repositories.schools.findById(base.actor.schoolId)
  if (school?.ownerSubjectId) {
    const owners = await repositories.staffMembers.forSchool!(base.actor.schoolId).list({ subjectId: school.ownerSubjectId })
    for (const owner of owners)
      ids.add(owner.id)
  }
  return [...ids]
}
