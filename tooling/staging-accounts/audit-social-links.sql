-- Read-only aggregate for the source of export-accounts.sql.
-- No contact, raw subject or account IDs leave the database. The legacy
-- format does not establish issuer or audience, so none grant sign-in.
WITH exported AS (
  SELECT p.account_id, p.subject,
         CASE lower(p.provider::text)
           WHEN 'google' THEN 'google'
           WHEN 'apple' THEN 'apple'
           ELSE 'other'
         END AS provider_group,
         p.provider
  FROM identity.provider_link p
  JOIN identity.identifier i USING (account_id, kind, value)
  WHERE i.revoked_at IS NULL
), ownership AS (
  SELECT provider_group, provider, subject,
         count(*) AS rows_seen, count(DISTINCT account_id) AS owners
  FROM exported
  GROUP BY provider_group, provider, subject
)
SELECT provider_group, sum(rows_seen) AS preserved_rows,
       count(*) FILTER (WHERE owners > 1) AS ambiguous_subjects,
       0 AS activated_links
FROM ownership
GROUP BY provider_group
ORDER BY provider_group;
