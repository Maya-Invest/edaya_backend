import type { NotificationDispatchRequest, NotificationRecipientProfile } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import { isEventNotificationTemplateKey, readEventNotificationTemplate } from '@edaya/core'
import { assessmentDate } from '../../academics/marks-state'
import { AdministrationPolicy } from '../../administration/policy'
import { accessRepositoriesOf } from '../../shared/repositories'
import { loadParticipation, subjectRoster } from '../../subject-enrollment/participation'
import { ActorAssuranceLevel, AuthorizationError, createAccessPolicies, createGuardianActorMetadata, createStaffActorMetadata, createTeacherActorMetadata, denyResourceAccess } from '../access'
import { buildGuardianRecipientProfile, buildStaffRecipientProfile, buildStudentRecipientProfile, buildTeacherRecipientProfile } from './build-recipient-profile'
import { effectiveBusinessContacts, initialBusinessPreferences } from './business-preferences'
import { enrichRecipientProfile } from './resolve-notification-contact'

/** Re-evaluate on every channel attempt; revoked access cancels, infrastructure failures retry. */
export async function resolveNotificationDispatchRecipient(base: BaseSchoolService, request: NotificationDispatchRequest): Promise<NotificationRecipientProfile | undefined> {
  const baseRepositories = accessRepositoriesOf(base, ['administration', 'businessPreferences', 'conversations'])
  let profile: NotificationRecipientProfile | undefined
  try {
    profile = await base.atomicExecution.execute(async () => {
      const recipient = await base.access.notifications.recipient(request)
      const { assessmentId } = request.metadata
      if (assessmentId && request.eventKey === 'assessment.due_soon' && (recipient.kind === 'student' || recipient.kind === 'guardian')) {
        const assessment = await baseRepositories.assessments.findById(assessmentId)
        if (!assessment)
          denyResourceAccess()
        const roster = subjectRoster(await loadParticipation(baseRepositories, [assessment.classGroupId]), assessment.classSubjectId, await assessmentDate(assessment, baseRepositories))
        if (recipient.kind === 'student' ? !roster.includes(recipient.profile.id) : !recipient.links.some(link => roster.includes(link.studentId)))
          denyResourceAccess()
      }
      if (request.eventKey === 'conversation.message') {
        const { conversationId: id } = request.metadata
        const placement = id ? await baseRepositories.conversations.placement(request.schoolId, id) : undefined
        if (!placement || recipient.kind === 'student')
          denyResourceAccess()
        const context = { schoolId: request.schoolId, subjectId: request.subjectId, requestId: request.deliveryId, authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Verified }
        const actor = recipient.kind === 'guardian' ? createGuardianActorMetadata({ ...context, guardianId: recipient.profile.id }) : recipient.kind === 'teacher' ? createTeacherActorMetadata({ ...context, teacherId: recipient.profile.id }) : createStaffActorMetadata({ ...context, staffMemberId: recipient.profile.id })
        await createAccessPolicies({ actor, repositories: baseRepositories }).conversations.assertRead(placement)
      }
      switch (recipient.kind) {
        case 'staff': return buildStaffRecipientProfile(recipient.profile)
        case 'guardian': return buildGuardianRecipientProfile(recipient.profile, recipient.links)
        case 'student': return buildStudentRecipientProfile(recipient.profile)
        case 'teacher': return buildTeacherRecipientProfile(recipient.profile)
      }
    })
  }
  catch (error) {
    if (error instanceof AuthorizationError)
      return undefined
    throw error
  }
  if (!profile)
    return undefined
  const kind = profile.recipient.kind
  const prefsStore = baseRepositories.businessPreferences
  const managed = prefsStore && (kind === 'guardian' || kind === 'teacher')
  const savedSettings = managed ? await prefsStore.get({ schoolId: request.schoolId, profileId: profile.recipient.id, subjectId: request.subjectId, kind }) : undefined
  const settings = managed ? savedSettings ?? initialBusinessPreferences : undefined
  const needsSignIn = settings ? settings.emailSource === 'use_sign_in' || settings.phoneSource === 'use_sign_in' : kind !== 'guardian'
  const contact = needsSignIn ? await base.authContactResolver?.resolveBySubjectId(request.subjectId) : undefined
  const enriched = enrichRecipientProfile(profile, contact)
  const channels = enriched.preferences.channels ?? {}
  let selection: 'sms' | 'whatsapp' | 'school_default' = 'sms'
  if (settings) {
    Object.assign(enriched, effectiveBusinessContacts(settings, contact))
    Object.assign(channels, {
      email: settings.emailEnabled,
      sms: settings.phoneEnabled,
      push: savedSettings ? savedSettings.pushEnabled : (channels.push ?? settings.pushEnabled),
    })
    // Jobs created before per-recipient rendering carry no locale and keep the profile preference.
    enriched.locale = settings.locale ?? enriched.locale
    selection = settings.phoneMethod
  }
  // The language chosen when the delivery was rendered; it drives the WhatsApp template language.
  const { locale: renderedLocale } = request.metadata
  if (renderedLocale === 'fr' || renderedLocale === 'en')
    enriched.locale = renderedLocale
  const catalog = await base.templateService.resolveTemplateDocument(request.schoolId)
  const policy = catalog.phonePolicy?.business
  const store = baseRepositories.administration
  const effective = store && await new AdministrationPolicy(store).school(request.schoolId)
  const { notificationRoute: route } = request.metadata
  const preferred = effective?.notifications?.preferred
  if (selection === 'school_default' && route !== 'explicit' && (preferred === 'sms' || preferred === 'whatsapp'))
    selection = preferred
  const method = selection === 'school_default' ? policy?.default ?? (policy ? undefined : 'sms') : selection
  // Old jobs carry rendered SMS text only and retain their original method.
  const { templateVariables } = request.metadata
  enriched.phoneMethod = templateVariables ? method : 'sms'
  enriched.phoneMethodUnavailable = !enriched.phoneMethod || (!!policy && !policy.allowed.includes(enriched.phoneMethod))
  if (enriched.phoneMethodUnavailable)
    channels.sms = false
  if (isEventNotificationTemplateKey(request.eventKey)) {
    const entry = readEventNotificationTemplate(catalog, request.eventKey)
    channels.email = channels.email && entry.enable_email
    channels.push = channels.push && entry.enable_push
    channels.sms = channels.sms && entry.enable_sms
  }
  if (effective) {
    const eligible = (channel: 'email' | 'push' | 'sms' | 'whatsapp') =>
      effective.active && effective.allowedChannels.includes(channel)
      && (!effective.notifications || (effective.notifications.enabled.includes(channel)
        && (route === 'explicit' || (preferred === channel && (!route || route === 'legacy' || route === channel)))))
    channels.email = channels.email && eligible('email')
    channels.push = channels.push && eligible('push')
    channels.sms = channels.sms && !!enriched.phoneMethod && eligible(enriched.phoneMethod)
      && (method !== 'whatsapp' || enriched.phoneMethod === 'whatsapp')
  }
  enriched.preferences.channels = channels
  return enriched
}
