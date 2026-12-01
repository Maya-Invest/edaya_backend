DROP TABLE IF EXISTS activity_enrollments;
--> statement-breakpoint
DROP TABLE IF EXISTS class_activity_enrollments;
--> statement-breakpoint
DROP TABLE IF EXISTS activity_sessions;
--> statement-breakpoint
DROP TABLE IF EXISTS activities;
--> statement-breakpoint
DELETE FROM schedules WHERE schedule_kind = 'activity' OR activity_id IS NOT NULL;
--> statement-breakpoint
ALTER TABLE schedules DROP COLUMN IF EXISTS activity_id;
--> statement-breakpoint
DELETE FROM attendance_records WHERE activity_session_id IS NOT NULL;
--> statement-breakpoint
ALTER TABLE attendance_records DROP COLUMN IF EXISTS activity_session_id;
--> statement-breakpoint
DELETE FROM staff_assignments WHERE activity_session_id IS NOT NULL;
--> statement-breakpoint
ALTER TABLE staff_assignments DROP COLUMN IF EXISTS activity_session_id;
--> statement-breakpoint
UPDATE staff_assignments
SET permissions = COALESCE(
  (
    SELECT jsonb_agg(to_jsonb(el))
    FROM jsonb_array_elements_text(permissions) AS el
    WHERE el NOT IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements_text(permissions) AS el
  WHERE el IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
);
--> statement-breakpoint
DELETE FROM resource_assignments WHERE activity_session_id IS NOT NULL;
--> statement-breakpoint
ALTER TABLE resource_assignments DROP COLUMN IF EXISTS activity_session_id;
--> statement-breakpoint
ALTER TABLE school_notification_templates DROP COLUMN IF EXISTS activity_reminder;
--> statement-breakpoint
DELETE FROM staff_permission_assignments
WHERE permission IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE');
--> statement-breakpoint
DELETE FROM staff_permission_assignments
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(scopes) AS el
  WHERE el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity')
)
AND NOT EXISTS (
  SELECT 1 FROM jsonb_array_elements(scopes) AS el
  WHERE NOT (el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity'))
);
--> statement-breakpoint
UPDATE staff_permission_assignments
SET scopes = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(scopes) AS el
    WHERE NOT (el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity'))
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(scopes) AS el
  WHERE el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity')
);
--> statement-breakpoint
DELETE FROM staff_manual_permission_assignments
WHERE permission IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE');
--> statement-breakpoint
UPDATE staff_manual_permission_assignments
SET custom_scopes = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(custom_scopes) AS el
    WHERE NOT (el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity'))
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(custom_scopes) AS el
  WHERE el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity')
);
--> statement-breakpoint
UPDATE staff_manual_permission_assignments
SET warnings = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(warnings) AS el
    WHERE el->>'permission' NOT IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(warnings) AS el
  WHERE el->>'permission' IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
);
--> statement-breakpoint
UPDATE staff_permission_profile_bindings
SET custom_scopes = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(custom_scopes) AS el
    WHERE NOT (el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity'))
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(custom_scopes) AS el
  WHERE el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity')
);
--> statement-breakpoint
UPDATE staff_permission_profile_bindings
SET warnings = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(warnings) AS el
    WHERE el->>'permission' NOT IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(warnings) AS el
  WHERE el->>'permission' IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
);
--> statement-breakpoint
UPDATE staff_permission_scope_defaults
SET scopes = COALESCE(
  (
    SELECT jsonb_agg(el)
    FROM jsonb_array_elements(scopes) AS el
    WHERE NOT (el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity'))
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements(scopes) AS el
  WHERE el->>'kind' = 'activity' OR (el->>'kind' = 'all' AND el->>'grain' = 'activity')
);
--> statement-breakpoint
UPDATE staff_permission_profiles
SET permissions = COALESCE(
  (
    SELECT jsonb_agg(to_jsonb(el))
    FROM jsonb_array_elements_text(permissions) AS el
    WHERE el NOT IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
  ),
  '[]'::jsonb
)
WHERE EXISTS (
  SELECT 1 FROM jsonb_array_elements_text(permissions) AS el
  WHERE el IN ('ACTIVITY_READ', 'ACTIVITY_CREATE', 'ACTIVITY_MANAGE', 'ACTIVITY_ENROLLMENT_MANAGE')
);
