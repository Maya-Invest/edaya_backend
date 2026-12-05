CREATE TABLE platform_command_receipts (
  id text PRIMARY KEY, command text NOT NULL, caller_id text NOT NULL, request_id text NOT NULL,
  request_digest text NOT NULL, result_mode text NOT NULL CHECK (result_mode IN ('ordinary','secret-display')),
  status text NOT NULL CHECK (status IN ('claimed','completed')), result jsonb,
  created_at timestamptz NOT NULL DEFAULT now(), completed_at timestamptz,
  UNIQUE(command, caller_id, request_id)
);
--> statement-breakpoint
CREATE TABLE platform_command_audit (
  id text PRIMARY KEY, receipt_id text REFERENCES platform_command_receipts(id),
  source_event_id text UNIQUE, caller_id text NOT NULL, school_id text,
  event text NOT NULL, resource_type text NOT NULL, resource_id text NOT NULL, reason text,
  outcome text NOT NULL DEFAULT 'succeeded', created_at timestamptz NOT NULL DEFAULT now()
);
--> statement-breakpoint
CREATE INDEX platform_audit_history ON platform_command_audit(created_at DESC, id);
--> statement-breakpoint
CREATE INDEX platform_audit_school ON platform_command_audit(school_id, created_at DESC);
--> statement-breakpoint
CREATE TABLE platform_command_outbox (
  id text PRIMARY KEY, receipt_id text NOT NULL REFERENCES platform_command_receipts(id),
  kind text NOT NULL, version integer NOT NULL, resource_type text NOT NULL, resource_id text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(), completed_at timestamptz,
  available_at timestamptz NOT NULL DEFAULT now(), attempts integer NOT NULL DEFAULT 0,
  failure_code text
);
--> statement-breakpoint
CREATE TABLE administration_records (
  kind text NOT NULL CHECK (kind IN ('settings','school','organization','creation-invitation','ownership-transfer','support-case','support-grant')),
  id text NOT NULL, school_id text, revision integer NOT NULL CHECK (revision > 0),
  data jsonb NOT NULL CHECK (jsonb_typeof(data) = 'object'),
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY(kind,id)
);
--> statement-breakpoint
CREATE INDEX administration_school ON administration_records(kind,school_id);
--> statement-breakpoint
CREATE TABLE platform_usage_daily (
  school_id text NOT NULL, day date NOT NULL, actor_kind text NOT NULL CHECK (actor_kind IN ('human','machine')),
  requests bigint NOT NULL DEFAULT 0, PRIMARY KEY(school_id,day,actor_kind)
);
--> statement-breakpoint
ALTER TABLE platform_users ADD COLUMN revision integer NOT NULL DEFAULT 1;
