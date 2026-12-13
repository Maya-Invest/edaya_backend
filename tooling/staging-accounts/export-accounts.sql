-- psql -XqAt -v ON_ERROR_STOP=1. Use a read-only staging connection via PGSERVICE.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL statement_timeout = '60s';
SELECT json_build_object(
 'account', json_build_object('id',a.id,'name',a.name,'status',a.status,'securityVersion',a.security_version,'createdAt',a.created_at,
   'identifiers',COALESCE((SELECT json_agg(json_build_object('id',i.id,'kind',i.kind,'value',i.value,'verifiedAt',i.verified_at,'messagingPrimary',i.messaging_primary,'recoveryEligible',i.recovery_eligible) ORDER BY i.verified_at,i.id)
    FROM identity.identifier i WHERE i.account_id=a.id AND i.revoked_at IS NULL),'[]'::json)),
 'security',s.data,
 'language',CASE WHEN l.account_id IS NOT NULL THEN json_build_object('version',l.version,'locale',l.locale) END,
 'providers',COALESCE((SELECT json_agg(json_build_object('provider',p.provider,'subject',p.subject,'kind',p.kind,'value',p.value))
    FROM identity.provider_link p JOIN identity.identifier i USING(account_id,kind,value)
    WHERE p.account_id=a.id AND i.revoked_at IS NULL),'[]'::json),
 'terms',COALESCE((SELECT json_agg(json_build_object('version',t.version,'locale',t.locale,'documentHash',t.document_hash,'acceptedAt',t.accepted_at))
    FROM identity.terms_acceptance t WHERE t.account_id=a.id),'[]'::json))
 FROM identity.account a
 LEFT JOIN identity.security s ON s.account_id=a.id
 LEFT JOIN identity.notification_language l ON l.account_id=a.id
 ORDER BY a.id;
SELECT 'END:' || count(*) FROM identity.account;
COMMIT;
