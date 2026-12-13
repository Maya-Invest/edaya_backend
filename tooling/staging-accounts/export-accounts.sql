-- psql -XqAt -v ON_ERROR_STOP=1. Use a read-only staging connection via PGSERVICE.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL statement_timeout = '60s';
-- Aggregate the independent collections before joining them. Each source
-- contributes at most one row per account, including accounts with no links.
WITH identifiers AS (
 SELECT i.account_id,json_agg(json_build_object(
   'id',i.id,'kind',i.kind,'value',i.value,'verifiedAt',i.verified_at,
   'messagingPrimary',i.messaging_primary,'recoveryEligible',i.recovery_eligible)
   ORDER BY i.verified_at,i.id) AS items
 FROM identity.identifier i
 WHERE i.revoked_at IS NULL
 GROUP BY i.account_id
), providers AS (
 SELECT p.account_id,json_agg(json_build_object(
   'provider',p.provider,'subject',p.subject,'kind',p.kind,'value',p.value)) AS items
 FROM identity.provider_link p JOIN identity.identifier i USING(account_id,kind,value)
 WHERE i.revoked_at IS NULL
 GROUP BY p.account_id
), terms AS (
 SELECT t.account_id,json_agg(json_build_object(
   'version',t.version,'locale',t.locale,'documentHash',t.document_hash,'acceptedAt',t.accepted_at)) AS items
 FROM identity.terms_acceptance t
 GROUP BY t.account_id
)
SELECT json_build_object(
 'account', json_build_object('id',a.id,'name',a.name,'status',a.status,'securityVersion',a.security_version,'createdAt',a.created_at,
   'identifiers',COALESCE(i.items,'[]'::json)),
 'security',s.data,
 'language',CASE WHEN l.account_id IS NOT NULL THEN json_build_object('version',l.version,'locale',l.locale) END,
 'providers',COALESCE(p.items,'[]'::json),
 'terms',COALESCE(t.items,'[]'::json))
 FROM identity.account a
 LEFT JOIN identity.security s ON s.account_id=a.id
 LEFT JOIN identity.notification_language l ON l.account_id=a.id
 LEFT JOIN identifiers i ON i.account_id=a.id
 LEFT JOIN providers p ON p.account_id=a.id
 LEFT JOIN terms t ON t.account_id=a.id
 ORDER BY a.id;
SELECT 'END:' || count(*) FROM identity.account;
COMMIT;
