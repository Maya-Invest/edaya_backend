ALTER TABLE identity.identifier ADD COLUMN messaging_primary boolean NOT NULL DEFAULT false;
--> statement-breakpoint
UPDATE identity.identifier i SET messaging_primary = true FROM (
 SELECT account_id, kind FROM identity.identifier WHERE revoked_at IS NULL GROUP BY account_id, kind HAVING count(*) = 1
) single WHERE i.account_id = single.account_id AND i.kind = single.kind AND i.revoked_at IS NULL;
--> statement-breakpoint
CREATE UNIQUE INDEX identifier_messaging_primary ON identity.identifier(account_id, kind) WHERE revoked_at IS NULL AND messaging_primary;
