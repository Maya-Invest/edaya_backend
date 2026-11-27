ALTER TABLE student_health_profiles
  DROP COLUMN IF EXISTS medical_conditions,
  DROP COLUMN IF EXISTS medications,
  DROP COLUMN IF EXISTS clinical_notes,
  DROP COLUMN IF EXISTS last_visit;
--> statement-breakpoint
ALTER TABLE student_health_profiles
  ALTER COLUMN allergies TYPE text USING (
    CASE
      WHEN allergies IS NULL THEN NULL
      WHEN jsonb_typeof(allergies) = 'string' THEN allergies #>> '{}'
      ELSE allergies::text
    END
  );
--> statement-breakpoint
DELETE FROM attachments
WHERE owner_kind = 'student_health_profile';
--> statement-breakpoint
DELETE FROM staff_permission_assignments
WHERE permission IN ('STUDENT_HEALTH_READ', 'STUDENT_HEALTH_UPDATE')
  AND staff_id IN (
    SELECT id FROM staff_members WHERE account_kind = 'service'
  );
--> statement-breakpoint
DELETE FROM staff_manual_permission_assignments
WHERE permission IN ('STUDENT_HEALTH_READ', 'STUDENT_HEALTH_UPDATE')
  AND staff_id IN (
    SELECT id FROM staff_members WHERE account_kind = 'service'
  );
