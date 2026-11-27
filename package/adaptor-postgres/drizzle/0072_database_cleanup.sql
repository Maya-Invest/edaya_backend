ALTER TABLE schools DROP COLUMN IF EXISTS consortium_id;
--> statement-breakpoint
DROP TABLE IF EXISTS consortiums;
--> statement-breakpoint
DROP TABLE IF EXISTS human_identifier_claims;
--> statement-breakpoint
DROP TABLE IF EXISTS human_identifier_counters;
--> statement-breakpoint
ALTER TABLE subjects DROP COLUMN IF EXISTS legacy_code;
--> statement-breakpoint
DROP TABLE IF EXISTS notify.devices_unscoped_legacy;
--> statement-breakpoint
DROP TABLE IF EXISTS notify.devices_pre_installation;
--> statement-breakpoint
DROP TABLE IF EXISTS logbook_legacy_entries;
--> statement-breakpoint
DROP TABLE IF EXISTS logbook_legacy_workflows;
