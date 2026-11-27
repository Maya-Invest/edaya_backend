# EDaya WhatsApp template catalog

**Team review draft · 24 November 2026**

EDaya uses **16 template types in French and English**, for **32 language mappings**. The two verification-code names below are already configured. The invitation and 14 business events account for the other 30 mappings. Their names, copy, and button labels are proposals pending approval.

## Verification code and account invitation

| Purpose and template name | Body variables in order | French body | English body |
| --- | --- | --- | --- |
| Verification code · existing FR `authentification_edaya`, EN `authentification_edaya_en` | `code` | Votre code de vérification est {{1}}. Ce code expire dans 5 minutes. | Your verification code is {{1}}. This code expires in 5 minutes. |
| Account invitation · proposed `account_invitation_link` | `inviteeName`, `schoolName`, `expiresAt` (+ URL button suffix `{actorKind}/{invitationToken}`) | Bonjour {{1}}, {{2}} vous invite sur EDaya. Ouvrez votre invitation avant le {{3}}. | Hello {{1}}, {{2}} invites you to EDaya. Open your invitation before {{3}}. |

| Template | French button | English button | Button value |
| --- | --- | --- | --- |
| Verification code | Copier le code | Copy code | The same `code` as body parameter `{{1}}`. The five-minute expiry is fixed in the template. The wording above illustrates the configured OTP flow. The exact existing text can be checked in WhatsApp Manager. |
| Account invitation | Accepter l’invitation | Accept invitation | Dynamic URL button based on `https://app.edayaplus.com/invite/{{1}}` with suffix `{actorKind}/{invitationToken}`. |

The configuration uses the locale codes `fr` and `en` for the existing OTP templates. [Configured names](../../apps/api/config.production.jsonc) · [Verification-code settings](phone-verification.md#whatsapp-setup) · [Button implementation](../../package/adaptor-whatsapp/src/index.ts)

## Business notifications

Each row proposes one template name with two translations. The variables fill `{{1}}`, `{{2}}`, and `{{3}}` in the order shown. All 14 use a text body. The school’s delivery policy and the recipient’s preferences determine which messages are sent. [Event catalog](../../package/domain-core/src/domain/messaging/notification-template-keys.ts) · [Delivery policy](../architecture/notification-router.md)

| Proposed template name | Body variables in order | French body | English body |
| --- | --- | --- | --- |
| `announcement_published` | `schoolName`, `announcementTitle` | L’établissement {{1}} a publié l’annonce « {{2}} ». Retrouvez-la dans EDaya. | Your school, {{1}}, has published “{{2}}”. Open EDaya to read the announcement. |
| `report_card_published` | `studentName`, `periodName` | Le bulletin de {{1}} pour la période {{2}} est disponible dans EDaya. | The report card for {{1}} for the period {{2}} is available in EDaya. |
| `attendance_recorded` | `studentName`, `sessionDate` | Le registre de présence de {{1}} a été mis à jour pour le {{2}}. Consultez le détail dans EDaya. | The attendance record for {{1}} has been updated for {{2}}. Open EDaya for details. |
| `assessment_result_recorded` | `assessmentTitle`, `studentName` | Le résultat de l’évaluation « {{1}} » est disponible pour {{2}}. Consultez-le dans EDaya. | A result for “{{1}}” is available for {{2}}. Open EDaya to view it. |
| `incident_recorded` | `studentName` | L’établissement a consigné une observation concernant {{1}}. Consultez le détail dans EDaya. | The school has recorded a note about {{1}}. Open EDaya for details. |
| `assessment_due_soon` | `assessmentTitle`, `dueDateLabel` | Le devoir « {{1}} » est à rendre le {{2}}. Retrouvez les consignes dans EDaya. | The assignment “{{1}}” is due on {{2}}. Open EDaya for the assignment details. |
| `activity_reminder` | `activityName`, `startDate` | L’activité « {{1}} » commence le {{2}}. Retrouvez les informations pratiques dans EDaya. | The activity “{{1}}” starts on {{2}}. Open EDaya for the activity details. |
| `calendar_event_reminder` | `eventTitle`, `startDate` | L’événement « {{1}} » débute le {{2}}. Consultez le calendrier de l’établissement dans EDaya. | The event “{{1}}” starts on {{2}}. View the school calendar in EDaya for details. |
| `student_photo_approved` | `studentName` | La photo de profil de {{1}} a été approuvée. Elle est maintenant visible dans EDaya. | The profile photo for {{1}} has been approved. It is now visible in EDaya. |
| `student_photo_rejected` | `studentName` | La photo proposée pour {{1}} n’a pas été acceptée. Ouvrez le profil dans EDaya pour consulter la décision. | The photo submitted for {{1}} was declined. Open the profile in EDaya to review the decision. |
| `family_feedback_opened` | `studentName`, `subjectName`, `closesAtLabel` | Le questionnaire concernant {{1}} pour le cours de {{2}} est ouvert. Vous pouvez donner votre avis dans EDaya jusqu’au {{3}}. | You can share feedback on {{1}}’s {{2}} class. The questionnaire is open in EDaya until {{3}}. |
| `family_feedback_reminder` | `studentName`, `subjectName`, `closesAtLabel` | Le questionnaire concernant {{1}} pour le cours de {{2}} est encore ouvert. Vous pouvez répondre dans EDaya jusqu’au {{3}}. | The feedback questionnaire for {{1}}’s {{2}} class is still open. You can respond in EDaya until {{3}}. |
| `family_feedback_published` | `subjectName`, `classGroupName` | La synthèse des avis des familles pour le cours de {{1}} du groupe {{2}} est disponible. Consultez-la dans votre espace enseignant EDaya. | The family feedback summary for {{1}}, group {{2}}, is available. View it in your EDaya teacher workspace. |
| `family_feedback_purge_reminder` | `subjectName`, `classGroupName`, `purgeAtLabel` | Les réponses individuelles au questionnaire sur le cours de {{1}} du groupe {{2}} seront supprimées le {{3}}. Consultez la campagne dans EDaya. | Individual responses to the feedback questionnaire for {{1}}, group {{2}}, are scheduled for deletion on {{3}}. Review the campaign in EDaya. |

For an announcement from Collège Horizon titled *Réunion de rentrée*, a family would receive this message in French.

> L’établissement Collège Horizon a publié l’annonce « Réunion de rentrée ». Retrouvez-la dans EDaya.

## Additional variables for copy review

The following fields are also allowed for their respective templates. If the team adds one to a body, record its position in the adapter’s parameter list for that language. Every selected body variable must have a nonempty value at send time. [Variable definitions](../../package/domain-core/src/domain/messaging/notification-template-variables.ts) · [Adapter validation](../../package/adaptor-whatsapp/src/index.ts)

| Template | Additional fields |
| --- | --- |
| `account_invitation` | `actorKind` |
| `announcement_published` | `announcementBody`, `announcementBodyShort`, `priorityLabel` |
| `report_card_published` | `schoolName`, `classGroupName` |
| `attendance_recorded` | `schoolName`, `status`, `statusLabel`, `sessionTitle`, `sessionTime`, `sessionTimeRange`, `classGroupName` |
| `assessment_result_recorded` | `schoolName`, `subjectName`, `periodName`, `score`, `maxScore`, `scoreDisplay` |
| `incident_recorded` | `schoolName`, `incidentTitle`, `incidentDescription`, `incidentDate`, `incidentKindLabel` |
| `assessment_due_soon` | `schoolName`, `dueDate`, `classGroupName`, `subjectName` |
| `activity_reminder` | `schoolName`, `endDate`, `dateRange`, `activitySchedule`, `coachName`, `activityCategory` |
| `calendar_event_reminder` | `schoolName`, `endDate`, `dateRange`, `scopeLabel` |
| `student_photo_approved` | `schoolName`* |
| `student_photo_rejected` | `schoolName`*, `rejectionReason` |
| `family_feedback_opened`, `family_feedback_reminder` | `schoolName`*, `teacherName`, `classGroupName`, `periodName` |
| `family_feedback_published` | `schoolName`*, `teacherName`, `periodName` |
| `family_feedback_purge_reminder` | `schoolName`*, `periodName` |

\* The two photo events and four family-feedback events currently omit `schoolName` from their payloads. The announcement event already supplies it. [Photo events](../../package/domain-service/src/capabilities/notifications/handlers/student-photo-reviewed.ts) · [Family feedback events](../../package/domain-service/src/capabilities/family-feedback/notifications.ts) · [Announcement event](../../package/domain-service/src/capabilities/notifications/handlers/announcement-published.ts)

**Locale review.** Several event dates are formatted in French before the adapter selects the recipient’s language. Check the rendered date in both languages when qualifying attendance, assignments, and reminders. [Date formatter](../../package/domain-service/src/capabilities/notifications/templates/format-notification-variables.ts)
