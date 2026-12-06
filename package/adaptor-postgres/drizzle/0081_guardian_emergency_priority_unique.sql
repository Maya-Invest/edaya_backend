WITH ranked AS (
  SELECT id,
         ROW_NUMBER() OVER (
           PARTITION BY school_id, student_id, emergency_contact_priority
           ORDER BY created_at ASC, id ASC
         ) AS rn
  FROM guardian_student_links
  WHERE emergency_contact_priority IS NOT NULL
)
UPDATE guardian_student_links
SET emergency_contact_priority = NULL
WHERE id IN (SELECT id FROM ranked WHERE rn > 1);
--> statement-breakpoint
CREATE UNIQUE INDEX IF NOT EXISTS guardian_student_links_student_emergency_priority_uidx
  ON guardian_student_links (school_id, student_id, emergency_contact_priority)
  WHERE emergency_contact_priority IS NOT NULL;
