CREATE TABLE identity.platform_operator_command (
  id text PRIMARY KEY,
  operator_id text NOT NULL,
  request_id text NOT NULL,
  digest text NOT NULL,
  subject_id text NOT NULL REFERENCES identity.account(id),
  reason text NOT NULL,
  created_at timestamptz NOT NULL,
  projected_at timestamptz,
  UNIQUE(operator_id, request_id)
);
--> statement-breakpoint
CREATE INDEX platform_operator_command_unprojected ON identity.platform_operator_command(created_at) WHERE projected_at IS NULL;
