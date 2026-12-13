// Bilingual notification copy, indexed by school event and field.
use super::Entry;
pub(super) const CATALOG: &[Entry] = &[
    Entry {
        key: "announcement.published",
        field: "announcementPublished",
        text: [
            [
                "{{schoolName}}: {{announcementTitle}}",
                "{{announcementBodyShort}}",
                "<p>{{announcementBody}}</p>",
                "{{schoolName}}: {{announcementTitle}} — {{announcementBodyShort}}",
            ],
            [
                "{{schoolName}}: {{announcementTitle}}",
                "{{announcementBodyShort}}",
                "<p>{{announcementBody}}</p>",
                "{{schoolName}}: {{announcementTitle}} — {{announcementBodyShort}}",
            ],
        ],
    },
    Entry {
        key: "report_card.published",
        field: "reportCardPublished",
        text: [
            [
                "Bulletin — {{studentName}}",
                "Les résultats de {{periodName}} pour {{classGroupName}} sont disponibles.",
                "<p>Les résultats de {{periodName}} pour {{classGroupName}} sont disponibles.</p>",
                "Bulletin — {{studentName}}: Les résultats de {{periodName}} pour {{classGroupName}} sont disponibles.",
            ],
            [
                "Report card — {{studentName}}",
                "{{periodName}} results for {{classGroupName}} are available.",
                "<p>{{periodName}} results for {{classGroupName}} are available.</p>",
                "Report card — {{studentName}}: {{periodName}} results for {{classGroupName}} are available.",
            ],
        ],
    },
    Entry {
        key: "attendance.recorded",
        field: "attendanceRecorded",
        text: [
            [
                "{{studentName}} — {{statusLabel}}",
                "{{sessionTitle}} le {{sessionDate}} à {{sessionTime}} ({{classGroupName}})",
                "<p>{{sessionTitle}} le {{sessionDate}} à {{sessionTime}} ({{classGroupName}})</p>",
                "{{studentName}} — {{statusLabel}}: {{sessionTitle}} le {{sessionDate}} à {{sessionTime}} ({{classGroupName}})",
            ],
            [
                "{{studentName}} — {{statusLabel}}",
                "{{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})",
                "<p>{{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})</p>",
                "{{studentName}} — {{statusLabel}}: {{sessionTitle}} on {{sessionDate}} at {{sessionTime}} ({{classGroupName}})",
            ],
        ],
    },
    Entry {
        key: "assessment.result_recorded",
        field: "assessmentResultRecorded",
        text: [
            [
                "{{studentName}} — {{assessmentTitle}}",
                "Note {{scoreDisplay}} · {{subjectName}}",
                "<p>Note {{scoreDisplay}} · {{subjectName}}</p>",
                "{{studentName}} — {{assessmentTitle}}: Note {{scoreDisplay}} · {{subjectName}}",
            ],
            [
                "{{studentName}} — {{assessmentTitle}}",
                "Score {{scoreDisplay}} · {{subjectName}}",
                "<p>Score {{scoreDisplay}} · {{subjectName}}</p>",
                "{{studentName}} — {{assessmentTitle}}: Score {{scoreDisplay}} · {{subjectName}}",
            ],
        ],
    },
    Entry {
        key: "incident.recorded",
        field: "incidentRecorded",
        text: [
            [
                "{{studentName}} — {{incidentTitle}}",
                "{{incidentKindLabel}} le {{incidentDate}}. {{incidentDescription}}",
                "<p>{{incidentKindLabel}} le {{incidentDate}}. {{incidentDescription}}</p>",
                "{{studentName}} — {{incidentTitle}}: {{incidentKindLabel}} le {{incidentDate}}. {{incidentDescription}}",
            ],
            [
                "{{studentName}} — {{incidentTitle}}",
                "{{incidentKindLabel}} on {{incidentDate}}. {{incidentDescription}}",
                "<p>{{incidentKindLabel}} on {{incidentDate}}. {{incidentDescription}}</p>",
                "{{studentName}} — {{incidentTitle}}: {{incidentKindLabel}} on {{incidentDate}}. {{incidentDescription}}",
            ],
        ],
    },
    Entry {
        key: "assessment.due_soon",
        field: "assessmentDueSoon",
        text: [
            [
                "{{assessmentTitle}} à rendre le {{dueDateLabel}}",
                "{{subjectName}} · {{classGroupName}} — à rendre le {{dueDateLabel}}",
                "<p>{{subjectName}} · {{classGroupName}} — à rendre le {{dueDateLabel}}</p>",
                "{{assessmentTitle}} à rendre le {{dueDateLabel}}: {{subjectName}} · {{classGroupName}} — à rendre le {{dueDateLabel}}",
            ],
            [
                "{{assessmentTitle}} due {{dueDateLabel}}",
                "{{subjectName}} · {{classGroupName}} — due {{dueDateLabel}}",
                "<p>{{subjectName}} · {{classGroupName}} — due {{dueDateLabel}}</p>",
                "{{assessmentTitle}} due {{dueDateLabel}}: {{subjectName}} · {{classGroupName}} — due {{dueDateLabel}}",
            ],
        ],
    },
    Entry {
        key: "calendar.event_reminder",
        field: "calendarEventReminder",
        text: [
            [
                "Rappel : {{eventTitle}}",
                "{{dateRange}} · {{scopeLabel}}",
                "<p>{{dateRange}} · {{scopeLabel}}</p>",
                "Rappel : {{eventTitle}}: {{dateRange}} · {{scopeLabel}}",
            ],
            [
                "Reminder: {{eventTitle}}",
                "{{dateRange}} · {{scopeLabel}}",
                "<p>{{dateRange}} · {{scopeLabel}}</p>",
                "Reminder: {{eventTitle}}: {{dateRange}} · {{scopeLabel}}",
            ],
        ],
    },
    Entry {
        key: "student_photo.approved",
        field: "studentPhotoApproved",
        text: [
            [
                "Photo approuvée — {{studentName}}",
                "Le portrait de {{studentName}} est maintenant publié.",
                "<p>Le portrait de {{studentName}} est maintenant publié.</p>",
                "Photo approuvée — {{studentName}}: Le portrait de {{studentName}} est maintenant publié.",
            ],
            [
                "Photo approved — {{studentName}}",
                "The portrait for {{studentName}} is now published.",
                "<p>The portrait for {{studentName}} is now published.</p>",
                "Photo approved — {{studentName}}: The portrait for {{studentName}} is now published.",
            ],
        ],
    },
    Entry {
        key: "student_photo.rejected",
        field: "studentPhotoRejected",
        text: [
            [
                "Photo non approuvée — {{studentName}}",
                "{{rejectionReason}}",
                "<p>{{rejectionReason}}</p>",
                "Photo non approuvée — {{studentName}}: {{rejectionReason}}",
            ],
            [
                "Photo not approved — {{studentName}}",
                "{{rejectionReason}}",
                "<p>{{rejectionReason}}</p>",
                "Photo not approved — {{studentName}}: {{rejectionReason}}",
            ],
        ],
    },
    Entry {
        key: "family_feedback.opened",
        field: "familyFeedbackOpened",
        text: [
            [
                "{{schoolName}} — {{campaignTitle}}",
                "Votre avis est demandé pour {{targetCount}} matière(s) avant le {{closesAtLabel}}.",
                "<p>Votre avis est demandé pour {{targetCount}} matière(s) avant le {{closesAtLabel}}.</p><p><a href=\"{{feedbackUrl}}\">Donner mon avis</a></p>",
                "{{schoolName}} — {{campaignTitle}}: Votre avis est demandé pour {{targetCount}} matière(s) avant le {{closesAtLabel}}.",
            ],
            [
                "{{schoolName}} — {{campaignTitle}}",
                "Your family feedback is requested for {{targetCount}} subject(s) before {{closesAtLabel}}.",
                "<p>Your family feedback is requested for {{targetCount}} subject(s) before {{closesAtLabel}}.</p><p><a href=\"{{feedbackUrl}}\">Submit feedback</a></p>",
                "{{schoolName}} — {{campaignTitle}}: Your family feedback is requested for {{targetCount}} subject(s) before {{closesAtLabel}}.",
            ],
        ],
    },
    Entry {
        key: "family_feedback.reminder",
        field: "familyFeedbackReminder",
        text: [
            [
                "Rappel : {{campaignTitle}}",
                "Il reste {{pendingCount}} questionnaire(s) à remplir avant le {{closesAtLabel}}.",
                "<p>Il reste {{pendingCount}} questionnaire(s) à remplir avant le {{closesAtLabel}}.</p><p><a href=\"{{feedbackUrl}}\">Compléter mon avis</a></p>",
                "Rappel : {{campaignTitle}}: Il reste {{pendingCount}} questionnaire(s) à remplir avant le {{closesAtLabel}}.",
            ],
            [
                "Reminder: {{campaignTitle}}",
                "{{pendingCount}} pending feedback form(s) remaining before {{closesAtLabel}}.",
                "<p>{{pendingCount}} pending feedback form(s) remaining before {{closesAtLabel}}.</p><p><a href=\"{{feedbackUrl}}\">Complete feedback</a></p>",
                "Reminder: {{campaignTitle}}: {{pendingCount}} pending feedback form(s) remaining before {{closesAtLabel}}.",
            ],
        ],
    },
    Entry {
        key: "family_feedback.published",
        field: "familyFeedbackPublished",
        text: [
            [
                "Avis des familles publiés — {{campaignTitle}}",
                "Les résultats agrégés de {{targetCount}} évaluation(s) classe/matière sont disponibles.",
                "<p>Les résultats agrégés de {{targetCount}} évaluation(s) classe/matière sont disponibles.</p>",
                "Avis des familles publiés — {{campaignTitle}}: Les résultats agrégés de {{targetCount}} évaluation(s) classe/matière sont disponibles.",
            ],
            [
                "Family feedback published — {{campaignTitle}}",
                "Aggregated results across {{targetCount}} class/subject evaluation(s) are available.",
                "<p>Aggregated results across {{targetCount}} class/subject evaluation(s) are available.</p>",
                "Family feedback published — {{campaignTitle}}: Aggregated results across {{targetCount}} class/subject evaluation(s) are available.",
            ],
        ],
    },
    Entry {
        key: "family_feedback.purge_reminder",
        field: "familyFeedbackPurgeReminder",
        text: [
            [
                "Les commentaires des familles vont être supprimés",
                "Les réponses brutes de {{campaignTitle}} seront supprimées le {{purgeAtLabel}}.",
                "<p>Les réponses brutes de {{campaignTitle}} seront supprimées le {{purgeAtLabel}}.</p>",
                "Les commentaires des familles vont être supprimés: Les réponses brutes de {{campaignTitle}} seront supprimées le {{purgeAtLabel}}.",
            ],
            [
                "Family feedback comments will be deleted",
                "Raw answers for {{campaignTitle}} will be deleted on {{purgeAtLabel}}.",
                "<p>Raw answers for {{campaignTitle}} will be deleted on {{purgeAtLabel}}.</p>",
                "Family feedback comments will be deleted: Raw answers for {{campaignTitle}} will be deleted on {{purgeAtLabel}}.",
            ],
        ],
    },
];
