-- Simplify Family Feedback to school-defined templates and multi-class campaigns with per-target snapshotting.
DROP TABLE IF EXISTS family_feedback_comment_read_audit;
--> statement-breakpoint
DROP TABLE IF EXISTS family_feedback_snapshots;
--> statement-breakpoint
DROP TABLE IF EXISTS family_feedback_responses;
--> statement-breakpoint
DROP TABLE IF EXISTS family_feedback_slots;
--> statement-breakpoint
DROP TABLE IF EXISTS family_feedback_campaigns;
--> statement-breakpoint
CREATE TABLE family_feedback_templates (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  title text NOT NULL,
  description text,
  questions jsonb NOT NULL,
  allow_comment boolean NOT NULL DEFAULT false,
  is_default boolean NOT NULL DEFAULT false,
  archived_at timestamp,
  created_at timestamp NOT NULL,
  updated_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE INDEX family_feedback_templates_school_id_idx ON family_feedback_templates USING btree (school_id);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_templates_default_uidx ON family_feedback_templates USING btree (school_id) WHERE is_default = true AND archived_at IS NULL;
--> statement-breakpoint
CREATE TABLE family_feedback_campaigns (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  title text NOT NULL,
  academic_year_id text NOT NULL,
  academic_period_id text,
  template_id text NOT NULL,
  template_snapshot jsonb,
  status text NOT NULL,
  opens_at timestamp,
  closes_at timestamp,
  opened_at timestamp,
  closed_at timestamp,
  cancelled_at timestamp,
  published_at timestamp,
  archived_at timestamp,
  answers_purged_at timestamp,
  created_at timestamp NOT NULL,
  updated_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE INDEX family_feedback_campaigns_school_id_idx ON family_feedback_campaigns USING btree (school_id);
--> statement-breakpoint
CREATE INDEX family_feedback_campaigns_status_idx ON family_feedback_campaigns USING btree (school_id, status);
--> statement-breakpoint
CREATE INDEX family_feedback_campaigns_year_idx ON family_feedback_campaigns USING btree (school_id, academic_year_id);
--> statement-breakpoint
CREATE INDEX family_feedback_campaigns_template_idx ON family_feedback_campaigns USING btree (school_id, template_id);
--> statement-breakpoint
CREATE TABLE family_feedback_campaign_classes (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  class_group_id text NOT NULL,
  created_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_campaign_classes_uidx ON family_feedback_campaign_classes USING btree (school_id, campaign_id, class_group_id);
--> statement-breakpoint
CREATE INDEX family_feedback_campaign_classes_campaign_idx ON family_feedback_campaign_classes USING btree (school_id, campaign_id);
--> statement-breakpoint
CREATE TABLE family_feedback_targets (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  class_group_id text NOT NULL,
  class_subject_id text NOT NULL,
  teacher_assignment_id text NOT NULL,
  teacher_id text NOT NULL,
  subject_id text NOT NULL,
  class_name_snapshot text NOT NULL,
  subject_name_snapshot text NOT NULL,
  teacher_name_snapshot text NOT NULL,
  theme_draft text,
  created_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_targets_assignment_uidx ON family_feedback_targets USING btree (school_id, campaign_id, teacher_assignment_id);
--> statement-breakpoint
CREATE INDEX family_feedback_targets_campaign_idx ON family_feedback_targets USING btree (school_id, campaign_id);
--> statement-breakpoint
CREATE INDEX family_feedback_targets_teacher_idx ON family_feedback_targets USING btree (school_id, teacher_id);
--> statement-breakpoint
CREATE TABLE family_feedback_slots (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  target_id text NOT NULL,
  student_id text NOT NULL,
  status text NOT NULL,
  completing_guardian_id text,
  completed_at timestamp,
  created_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_slots_identity_uidx ON family_feedback_slots USING btree (school_id, campaign_id, target_id, student_id);
--> statement-breakpoint
CREATE INDEX family_feedback_slots_campaign_idx ON family_feedback_slots USING btree (school_id, campaign_id, status);
--> statement-breakpoint
CREATE INDEX family_feedback_slots_target_idx ON family_feedback_slots USING btree (school_id, target_id, status);
--> statement-breakpoint
CREATE INDEX family_feedback_slots_student_idx ON family_feedback_slots USING btree (school_id, student_id);
--> statement-breakpoint
CREATE TABLE family_feedback_responses (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  target_id text NOT NULL,
  slot_id text NOT NULL,
  answers jsonb NOT NULL,
  comment text,
  created_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_responses_slot_uidx ON family_feedback_responses USING btree (school_id, slot_id);
--> statement-breakpoint
CREATE INDEX family_feedback_responses_campaign_idx ON family_feedback_responses USING btree (school_id, campaign_id);
--> statement-breakpoint
CREATE INDEX family_feedback_responses_target_idx ON family_feedback_responses USING btree (school_id, target_id);
--> statement-breakpoint
CREATE TABLE family_feedback_snapshots (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  target_id text NOT NULL,
  teacher_id text NOT NULL,
  payload jsonb NOT NULL,
  published_at timestamp NOT NULL,
  published_by_staff_id text NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX family_feedback_snapshots_target_uidx ON family_feedback_snapshots USING btree (school_id, target_id);
--> statement-breakpoint
CREATE INDEX family_feedback_snapshots_campaign_idx ON family_feedback_snapshots USING btree (school_id, campaign_id);
--> statement-breakpoint
CREATE INDEX family_feedback_snapshots_teacher_idx ON family_feedback_snapshots USING btree (school_id, teacher_id);
--> statement-breakpoint
CREATE TABLE family_feedback_comment_read_audit (
  id text PRIMARY KEY NOT NULL,
  school_id text NOT NULL,
  campaign_id text NOT NULL,
  target_id text NOT NULL,
  actor_id text NOT NULL,
  actor_kind text NOT NULL,
  subject_id text NOT NULL,
  read_at timestamp NOT NULL
);
--> statement-breakpoint
CREATE INDEX family_feedback_comment_read_audit_campaign_idx ON family_feedback_comment_read_audit USING btree (school_id, campaign_id);
--> statement-breakpoint
CREATE INDEX family_feedback_comment_read_audit_target_idx ON family_feedback_comment_read_audit USING btree (school_id, target_id);
--> statement-breakpoint
DO $$
DECLARE item record; op text; transition_tables text;
BEGIN
  FOR item IN SELECT * FROM (VALUES
    ('family_feedback_campaigns', 'advanceFamilyFeedbackCampaigns', 'r.school_id', ''),
    ('family_feedback_slots', 'advanceFamilyFeedbackCampaigns', 'r.school_id', '')
  ) AS t(tab, kinds, owner, joins) LOOP
    FOREACH op IN ARRAY ARRAY['INSERT', 'UPDATE', 'DELETE'] LOOP
      transition_tables := CASE op
        WHEN 'INSERT' THEN 'REFERENCING NEW TABLE AS new_rows'
        WHEN 'DELETE' THEN 'REFERENCING OLD TABLE AS old_rows'
        ELSE 'REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows'
      END;
      EXECUTE format(
        'CREATE TRIGGER %I AFTER %s ON %s %s FOR EACH STATEMENT EXECUTE FUNCTION scheduler_changed(%L,%L,%L,%L)',
        'scheduler_' || op || '_' || split_part(item.kinds, ',', 1),
        op,
        item.tab,
        transition_tables,
        item.kinds,
        item.owner,
        item.joins,
        'true'
      );
    END LOOP;
  END LOOP;
END $$;
