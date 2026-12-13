-- Retain the per-source batch limits and FIFO order across a single bridge call.
WITH commands AS (
    SELECT rowid AS position, scope, event, resource
    FROM command_outbox
    WHERE processed_at IS NULL AND event IN (
        'attendance.recorded', 'attendance.corrected', 'incident.recorded',
        'report_card.published', 'report_card.revised',
        'assessment.result_recorded', 'assessment.result_corrected',
        'requestTeacherCorrection', 'reviseTeacherCorrection',
        'approveTeacherCorrection', 'rejectTeacherCorrection',
        'assessment.correction_requested', 'approveAssessmentMarksCorrection',
        'rejectAssessmentMarksCorrection', 'student_photo.reviewed', 'conversation.message'
    )
    ORDER BY rowid LIMIT 64
), feedback AS (
    SELECT rowid AS position, event, campaign FROM feedback_outbox
    WHERE processed_at IS NULL ORDER BY rowid LIMIT 64
), reminders AS (
    SELECT rowid AS position, event, resource FROM reminder_changes
    ORDER BY rowid LIMIT 64
), pending AS (
    SELECT 1 AS source, position, scope, event, resource FROM commands
    UNION ALL
    SELECT 2, position, 'feedback', 'family_feedback.' || event, campaign FROM feedback
    UNION ALL
    SELECT 3, position, 'reminder', event, resource FROM reminders
)
SELECT json_array(scope, event, resource) AS doc
FROM pending ORDER BY source, position
