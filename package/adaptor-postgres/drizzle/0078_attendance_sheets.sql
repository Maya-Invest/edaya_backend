-- Attendance model rebuild: one sheet per attendance call (lesson session or class daily entry).
-- Records point at their sheet and carry school_id; anchors, per-record dates and the attendances table go away.
-- Record IDs are preserved so corrections, justifications, attachments and notifications stay valid.

-- 1. Rows that cannot be carried over are archived, never silently dropped.
CREATE TABLE attendance_records_archive (LIKE attendance_records INCLUDING DEFAULTS);
--> statement-breakpoint
ALTER TABLE attendance_records_archive
  ADD COLUMN archived_at timestamp NOT NULL DEFAULT now(),
  ADD COLUMN archive_reason text NOT NULL CHECK (archive_reason IN ('assessment_anchor', 'orphaned', 'duplicate'));
--> statement-breakpoint
INSERT INTO attendance_records_archive (id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, archive_reason)
SELECT id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, 'assessment_anchor'
FROM attendance_records WHERE assessment_id IS NOT NULL AND attendance_id IS NULL AND lesson_session_id IS NULL;
--> statement-breakpoint
DELETE FROM attendance_records WHERE assessment_id IS NOT NULL AND attendance_id IS NULL AND lesson_session_id IS NULL;
--> statement-breakpoint

-- 2. Sheets.
CREATE TABLE attendance_sheets (
  id text PRIMARY KEY,
  school_id text NOT NULL,
  class_group_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('lesson', 'daily')),
  lesson_session_id text,
  date timestamp NOT NULL,
  status text NOT NULL CHECK (status IN ('draft', 'submitted')),
  version integer NOT NULL DEFAULT 0 CHECK (version >= 0),
  draft_entries jsonb NOT NULL DEFAULT '[]'::jsonb,
  roster_student_ids jsonb NOT NULL DEFAULT '[]'::jsonb,
  submitted_at timestamp,
  submitted_by text,
  history jsonb NOT NULL DEFAULT '[]'::jsonb,
  created_at timestamp NOT NULL,
  updated_at timestamp NOT NULL,
  CHECK ((kind = 'lesson') = (lesson_session_id IS NOT NULL)),
  CHECK (status = 'draft' OR (submitted_at IS NOT NULL AND submitted_by IS NOT NULL))
);
--> statement-breakpoint

-- 2a. Daily sheets from class daily entries. Both legacy ID schemes collapse onto daily:<class>:<yyyy-mm-dd>.
INSERT INTO attendance_sheets (id, school_id, class_group_id, kind, date, status, submitted_at, submitted_by, created_at, updated_at)
SELECT DISTINCT ON (a.class_group_id, date_trunc('day', a.starts_at))
  'daily:' || a.class_group_id || ':' || to_char(a.starts_at, 'YYYY-MM-DD'),
  a.school_id, a.class_group_id, 'daily', date_trunc('day', a.starts_at), 'submitted', a.created_at,
  coalesce((SELECT r.created_by FROM attendance_records r JOIN attendances same ON same.id = r.attendance_id
            WHERE same.class_group_id = a.class_group_id AND date_trunc('day', same.starts_at) = date_trunc('day', a.starts_at) AND r.created_by IS NOT NULL
            ORDER BY r.created_at LIMIT 1), 'migration'),
  a.created_at, a.created_at
FROM attendances a
ORDER BY a.class_group_id, date_trunc('day', a.starts_at), a.created_at;
--> statement-breakpoint

-- 2b. Daily drafts that only exist as teacher call state.
INSERT INTO attendance_sheets (id, school_id, class_group_id, kind, date, status, created_at, updated_at)
SELECT st.target_id, st.school_id,
  substring(st.target_id FROM '^daily:(.*):\d{4}-\d{2}-\d{2}$'),
  'daily', to_date(substring(st.target_id FROM '(\d{4}-\d{2}-\d{2})$'), 'YYYY-MM-DD')::timestamp, 'draft', now(), now()
FROM teacher_workflow_states st
WHERE st.workflow = 'attendance' AND st.target_id ~ '^daily:.+:\d{4}-\d{2}-\d{2}$'
ON CONFLICT (id) DO NOTHING;
--> statement-breakpoint

-- 2c. Lesson sheets for every lesson with recorded attendance or teacher call state.
INSERT INTO attendance_sheets (id, school_id, class_group_id, kind, lesson_session_id, date, status, submitted_at, submitted_by, created_at, updated_at)
SELECT 'lesson:' || l.id, l.school_id, l.class_group_id, 'lesson', l.id, date_trunc('day', l.starts_at),
  CASE WHEN EXISTS (SELECT 1 FROM attendance_records r WHERE r.lesson_session_id = l.id) THEN 'submitted' ELSE 'draft' END,
  (SELECT min(r.created_at) FROM attendance_records r WHERE r.lesson_session_id = l.id),
  CASE WHEN EXISTS (SELECT 1 FROM attendance_records r WHERE r.lesson_session_id = l.id)
    THEN coalesce((SELECT r.created_by FROM attendance_records r WHERE r.lesson_session_id = l.id AND r.created_by IS NOT NULL ORDER BY r.created_at LIMIT 1), 'migration') END,
  l.created_at, l.created_at
FROM lesson_sessions l
WHERE l.id IN (
  SELECT lesson_session_id FROM attendance_records WHERE lesson_session_id IS NOT NULL
  UNION
  SELECT substring(target_id FROM 8) FROM teacher_workflow_states WHERE workflow = 'attendance' AND target_id LIKE 'lesson:%'
);
--> statement-breakpoint

-- 2d. Lift teacher call state (version, draft, roster, audit trail) onto the sheet.
UPDATE attendance_sheets sh SET
  version = coalesce((st.payload->>'version')::integer, 0),
  status = CASE WHEN sh.status = 'submitted' OR coalesce((st.payload->>'locked')::boolean, false) THEN 'submitted' ELSE 'draft' END,
  draft_entries = coalesce(st.payload->'payload'->'entries', '[]'::jsonb),
  roster_student_ids = coalesce(st.payload->'payload'->'rosterStudentIds', '[]'::jsonb),
  history = coalesce(st.payload->'history', '[]'::jsonb),
  submitted_at = coalesce(sh.submitted_at, (SELECT (h->>'at')::timestamp FROM jsonb_array_elements(coalesce(st.payload->'history', '[]'::jsonb)) h WHERE h->>'action' = 'submitted' ORDER BY h->>'at' DESC LIMIT 1)),
  submitted_by = coalesce(sh.submitted_by, (SELECT h->>'subjectId' FROM jsonb_array_elements(coalesce(st.payload->'history', '[]'::jsonb)) h WHERE h->>'action' = 'submitted' ORDER BY h->>'at' DESC LIMIT 1)),
  updated_at = now()
FROM teacher_workflow_states st
WHERE st.workflow = 'attendance' AND st.school_id = sh.school_id AND st.target_id = sh.id;
--> statement-breakpoint
UPDATE attendance_sheets SET submitted_at = coalesce(submitted_at, created_at), submitted_by = coalesce(submitted_by, 'migration')
WHERE status = 'submitted';
--> statement-breakpoint

-- 3. Records point at their sheet and carry the school.
ALTER TABLE attendance_records ADD COLUMN school_id text, ADD COLUMN sheet_id text;
--> statement-breakpoint
UPDATE attendance_records SET sheet_id = 'lesson:' || lesson_session_id WHERE lesson_session_id IS NOT NULL;
--> statement-breakpoint
UPDATE attendance_records r SET sheet_id = 'daily:' || a.class_group_id || ':' || to_char(a.starts_at, 'YYYY-MM-DD')
FROM attendances a WHERE a.id = r.attendance_id AND r.sheet_id IS NULL;
--> statement-breakpoint
UPDATE attendance_records r SET school_id = sh.school_id FROM attendance_sheets sh WHERE sh.id = r.sheet_id;
--> statement-breakpoint
INSERT INTO attendance_records_archive (id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, archive_reason)
SELECT id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, 'orphaned'
FROM attendance_records WHERE school_id IS NULL;
--> statement-breakpoint
DELETE FROM attendance_records WHERE school_id IS NULL;
--> statement-breakpoint

-- 4. One mark per student per sheet: keep the most recently updated, archive the rest.
INSERT INTO attendance_records_archive (id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, archive_reason)
SELECT id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, reason, notes, justified_at, justified_by_staff_id, corrected_at, corrected_by_staff_id, created_by, created_at, updated_at, 'duplicate'
FROM (SELECT r.*, row_number() OVER (PARTITION BY sheet_id, student_id ORDER BY updated_at DESC, id DESC) AS rank FROM attendance_records r) ranked
WHERE rank > 1;
--> statement-breakpoint
DELETE FROM attendance_records WHERE id IN (SELECT id FROM attendance_records_archive WHERE archive_reason = 'duplicate');
--> statement-breakpoint

-- 5. Final shape.
ALTER TABLE attendance_records
  ALTER COLUMN school_id SET NOT NULL,
  ALTER COLUMN sheet_id SET NOT NULL,
  DROP COLUMN attendance_id,
  DROP COLUMN lesson_session_id,
  DROP COLUMN assessment_id,
  DROP COLUMN date;
--> statement-breakpoint
CREATE UNIQUE INDEX attendance_records_sheet_student_uidx ON attendance_records USING btree (sheet_id, student_id);
--> statement-breakpoint
CREATE INDEX attendance_records_school_student_idx ON attendance_records USING btree (school_id, student_id);
--> statement-breakpoint
CREATE INDEX attendance_sheets_school_class_date_idx ON attendance_sheets USING btree (school_id, class_group_id, date);
--> statement-breakpoint
CREATE UNIQUE INDEX attendance_sheets_lesson_session_uidx ON attendance_sheets USING btree (lesson_session_id);
--> statement-breakpoint

-- 6. Call state now lives on the sheet; per-record correction state stays in teacher_workflow_states.
DELETE FROM teacher_workflow_states WHERE workflow = 'attendance' AND (target_id LIKE 'lesson:%' OR target_id LIKE 'daily:%');
--> statement-breakpoint
DROP TABLE attendances;
--> statement-breakpoint

-- 7. Sheets advance the student directory revision like the daily entries they replace.
DO $$
DECLARE
  event text;
  transition_tables text;
BEGIN
  FOREACH event IN ARRAY ARRAY['INSERT','DELETE','UPDATE','TRUNCATE'] LOOP
    transition_tables := CASE event
      WHEN 'INSERT' THEN 'REFERENCING NEW TABLE AS changed_new'
      WHEN 'DELETE' THEN 'REFERENCING OLD TABLE AS changed_old'
      WHEN 'UPDATE' THEN 'REFERENCING OLD TABLE AS changed_old NEW TABLE AS changed_new'
      ELSE ''
    END;
    EXECUTE format('CREATE TRIGGER %I AFTER %s ON attendance_sheets %s FOR EACH STATEMENT
      EXECUTE FUNCTION advance_student_directory_revision(%L,%L)',
      'directory_revision_' || lower(event), event, transition_tables, 'r.school_id', '');
  END LOOP;
END;
$$;
