-- Repair customized copy on databases that already ran the code cutover.
CREATE FUNCTION pg_temp.repair_invitation_links(value text) RETURNS text LANGUAGE plpgsql AS $$
DECLARE repaired text;
BEGIN
  -- Match through inline formatting inside each anchor, stopping at its own closing tag.
  repaired := regexp_replace(value, '<a(?=[[:space:]>])[^>]*?>.*?</a[[:space:]]*>', '{{invitationCode}}', 'gi');
  -- Malformed legacy markup or a literal URL also fails the catalog validator.
  -- Fall back for that field only. The delivery adapter appends localized instructions.
  IF repaired ~* 'inviteUrl|<a([[:space:]]|>)|https?://' THEN
    RETURN '{{invitationCode}}';
  END IF;
  RETURN repaired;
END;
$$;
--> statement-breakpoint
UPDATE school_notification_templates
SET account_invitation = jsonb_set(jsonb_set(jsonb_set(account_invitation,
  '{rich_message,subject}', to_jsonb(pg_temp.repair_invitation_links(account_invitation #>> '{rich_message,subject}'))),
  '{rich_message,body}', to_jsonb(pg_temp.repair_invitation_links(account_invitation #>> '{rich_message,body}'))),
  '{simple_message,body}', to_jsonb(pg_temp.repair_invitation_links(account_invitation #>> '{simple_message,body}')))
WHERE concat_ws(' ', account_invitation #>> '{rich_message,subject}',
  account_invitation #>> '{rich_message,body}', account_invitation #>> '{simple_message,body}')
  ~* 'inviteUrl|<a([[:space:]]|>)|https?://';
