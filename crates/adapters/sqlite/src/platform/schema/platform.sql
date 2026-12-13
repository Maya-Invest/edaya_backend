CREATE TABLE IF NOT EXISTS operators(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 subject TEXT GENERATED ALWAYS AS (json_extract(doc,'$.subjectId')) STORED NOT NULL UNIQUE,
 id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS system_settings(slot INTEGER PRIMARY KEY CHECK(slot=1), doc TEXT NOT NULL CHECK(json_valid(doc)));
CREATE TABLE IF NOT EXISTS organizations(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
 search TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tenants(
 doc TEXT NOT NULL CHECK(json_valid(doc)),
 id TEXT GENERATED ALWAYS AS (json_extract(doc,'$.id')) STORED NOT NULL UNIQUE,
 organization TEXT GENERATED ALWAYS AS (json_extract(doc,'$.policy.organizationId')) STORED REFERENCES organizations(id),
 active INTEGER GENERATED ALWAYS AS (json_extract(doc,'$.policy.active')) STORED NOT NULL,
 name_key TEXT NOT NULL,
 search TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS school_directory ON tenants(name_key,id);
CREATE TABLE IF NOT EXISTS daily_usage(
 school TEXT NOT NULL,day TEXT NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('human','machine')),
 requests INTEGER NOT NULL CHECK(requests>=0),PRIMARY KEY(day,kind,school)
);
CREATE TABLE IF NOT EXISTS invitation_cohort(id TEXT PRIMARY KEY, created_at TEXT NOT NULL, status TEXT NOT NULL, school TEXT);
CREATE INDEX IF NOT EXISTS invitations_by_time ON invitation_cohort(created_at);
CREATE TABLE IF NOT EXISTS support_cases(
    id TEXT PRIMARY KEY, status TEXT NOT NULL, school_id TEXT REFERENCES tenants(id),
    doc TEXT CHECK(doc IS NULL OR json_valid(doc)),search TEXT,created_at TEXT
);
CREATE INDEX IF NOT EXISTS cases_by_school ON support_cases(school_id,created_at DESC,id);
CREATE TABLE IF NOT EXISTS platform_jobs(
 id TEXT PRIMARY KEY,school TEXT, status TEXT NOT NULL, version INTEGER NOT NULL,
 kind TEXT NOT NULL,failure_code TEXT,attempts INTEGER NOT NULL DEFAULT 0,
 updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, next_attempt_at TEXT,lease_id TEXT,lease_expires_at TEXT
);
CREATE TABLE IF NOT EXISTS delivery_summary(
 id TEXT PRIMARY KEY,created_at TEXT NOT NULL,failed INTEGER NOT NULL,uncertain INTEGER NOT NULL,summary_only INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS deliveries_by_time ON delivery_summary(created_at);
CREATE TABLE IF NOT EXISTS inspection_reads(
 id TEXT PRIMARY KEY,actor TEXT NOT NULL,subject TEXT NOT NULL,operation TEXT NOT NULL,
 aggregate_kind TEXT NOT NULL,from_time TEXT NOT NULL,to_time TEXT NOT NULL,result_count INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS membership_index (
    subject TEXT NOT NULL,
    school TEXT NOT NULL,
    PRIMARY KEY(subject,school)
);
CREATE TABLE IF NOT EXISTS administration_changes(
    subject TEXT NOT NULL, actor TEXT NOT NULL, command TEXT NOT NULL, request_id TEXT NOT NULL,
    digest TEXT NOT NULL, result TEXT NOT NULL CHECK(json_valid(result)), resource TEXT NOT NULL,
    reason TEXT NOT NULL,recorded_at TEXT NOT NULL,
    PRIMARY KEY(subject,command,request_id)
);
CREATE TABLE IF NOT EXISTS support_grants(
    id TEXT PRIMARY KEY NOT NULL,operator_id TEXT NOT NULL REFERENCES operators(id),school_id TEXT REFERENCES tenants(id),revoked_at TEXT,
    doc TEXT CHECK(doc IS NULL OR json_valid(doc)),case_id TEXT REFERENCES support_cases(id),created_at TEXT,search TEXT
);
CREATE INDEX IF NOT EXISTS grants_by_school ON support_grants(school_id,created_at DESC,id);
CREATE INDEX IF NOT EXISTS tenant_organization ON tenants(organization);
CREATE TABLE IF NOT EXISTS platform_audit (
    id TEXT PRIMARY KEY,actor TEXT NOT NULL,school TEXT,action TEXT NOT NULL,
    resource_type TEXT NOT NULL,resource_id TEXT NOT NULL,reason TEXT,
    outcome TEXT NOT NULL CHECK(outcome IN ('succeeded','failed','denied')),created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS platform_audit_time ON platform_audit(created_at DESC,id);
CREATE INDEX IF NOT EXISTS platform_jobs_time ON platform_jobs(updated_at DESC,id);
CREATE VIEW IF NOT EXISTS diagnostic_jobs AS
 SELECT j.*,
    (school IS NOT NULL AND status IN ('failed','dead') AND version=1
      AND kind IN ('school-import.execute','document.preview','document.render','grading.recalculate')
      AND instr(coalesce(failure_code,''),'UNCERTAIN')=0
      AND NOT EXISTS(SELECT 1 FROM tenants t WHERE t.id=j.school AND t.active=0)) AS retryable
 FROM platform_jobs j
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE VIEW IF NOT EXISTS job_projections AS
 SELECT *,json_object('id',id,'schoolId',school,'kind',kind,'status',status,'attempts',attempts,
    'failureCode',failure_code,'updatedAt',strftime('%Y-%m-%dT%H:%M:%fZ',updated_at),
    'retryable',json(CASE retryable WHEN 1 THEN 'true' ELSE 'false' END)) AS doc FROM diagnostic_jobs;
CREATE TABLE IF NOT EXISTS delivery_reads(
 id TEXT PRIMARY KEY,actor TEXT NOT NULL,subject TEXT NOT NULL,operation TEXT NOT NULL,
 school TEXT,delivery TEXT,filters TEXT NOT NULL CHECK(json_valid(filters)),read_at TEXT NOT NULL,result_count INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS profile_preferences(
 scope TEXT PRIMARY KEY,doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE TABLE IF NOT EXISTS contact_challenges(
 id TEXT PRIMARY KEY,scope TEXT NOT NULL,subject TEXT NOT NULL,kind TEXT NOT NULL,
 destination TEXT NOT NULL,digest TEXT NOT NULL,created INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0,consumed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS contact_account ON contact_challenges(subject,created);
CREATE INDEX IF NOT EXISTS contact_destination ON contact_challenges(kind,destination,created);
CREATE INDEX IF NOT EXISTS contact_expiry ON contact_challenges(created);
CREATE TABLE IF NOT EXISTS integrations(
    doc TEXT NOT NULL CHECK(json_valid(doc)),key_hash TEXT NOT NULL,
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    school TEXT GENERATED ALWAYS AS (doc->>'$.schoolId') STORED NOT NULL REFERENCES tenants(id),
    client TEXT GENERATED ALWAYS AS (doc->>'$.clientId') STORED NOT NULL,
    created TEXT GENERATED ALWAYS AS (doc->>'$.createdAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS integrations_school ON integrations(school,client);
CREATE INDEX IF NOT EXISTS integrations_created ON integrations(created DESC,id);
CREATE TABLE IF NOT EXISTS administrative_invitations(
    id TEXT PRIMARY KEY,kind TEXT NOT NULL,school TEXT REFERENCES tenants(id),doc TEXT NOT NULL CHECK(json_valid(doc)),
    digest TEXT NOT NULL UNIQUE,envelope TEXT,search TEXT NOT NULL,
    created TEXT GENERATED ALWAYS AS (doc->>'$.createdAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS invitation_search ON administrative_invitations(kind,school,created DESC,id);
CREATE TABLE IF NOT EXISTS administrative_mail(
    id TEXT PRIMARY KEY,invitation_id TEXT NOT NULL REFERENCES administrative_invitations(id),
    version INTEGER NOT NULL,status TEXT NOT NULL, failure TEXT,UNIQUE(invitation_id,version)
);
CREATE INDEX IF NOT EXISTS mail_by_state ON administrative_mail(status);
CREATE TABLE IF NOT EXISTS provider_slots(provider TEXT PRIMARY KEY, next_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ownership_transfers (
    school TEXT PRIMARY KEY REFERENCES tenants(id),plan TEXT NOT NULL CHECK(json_valid(plan))
);
CREATE TABLE IF NOT EXISTS profile_routes(
    id TEXT PRIMARY KEY,school TEXT NOT NULL, digest TEXT UNIQUE NOT NULL,contact TEXT NOT NULL,revision INTEGER NOT NULL,
    kind TEXT NOT NULL,pending INTEGER NOT NULL,queued INTEGER NOT NULL,expires TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS route_contact ON profile_routes(contact,kind,pending);
CREATE INDEX IF NOT EXISTS route_mail ON profile_routes(queued,school);
CREATE TABLE IF NOT EXISTS school_reservations(
    school TEXT PRIMARY KEY, invitation TEXT NOT NULL UNIQUE REFERENCES administrative_invitations(id),
    doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE TABLE IF NOT EXISTS school_watermarks(school TEXT PRIMARY KEY,through INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS retryable_sources(id TEXT PRIMARY KEY REFERENCES platform_jobs(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS school_retries(id TEXT PRIMARY KEY REFERENCES retryable_sources(id) ON DELETE CASCADE,school TEXT NOT NULL);
-- Preserve a user's Identity preference when they join another school later.
CREATE TABLE IF NOT EXISTS language_outbox(
    subject TEXT NOT NULL, school TEXT NOT NULL, revision INTEGER NOT NULL,
    PRIMARY KEY(subject,school)
);
CREATE TRIGGER IF NOT EXISTS membership_language AFTER INSERT ON membership_index
BEGIN
    INSERT INTO language_outbox(subject,school,revision)
    SELECT NEW.subject,NEW.school,revision FROM account_languages WHERE subject=NEW.subject
    ON CONFLICT(subject,school) DO UPDATE SET revision=excluded.revision;
END;
CREATE TRIGGER IF NOT EXISTS initial_language AFTER INSERT ON account_languages
BEGIN
    INSERT INTO language_outbox(subject,school,revision)
    SELECT NEW.subject,school,NEW.revision FROM membership_index WHERE subject=NEW.subject
    ON CONFLICT(subject,school) DO UPDATE SET revision=excluded.revision;
END;
CREATE TRIGGER IF NOT EXISTS changed_language AFTER UPDATE ON account_languages
BEGIN
    INSERT INTO language_outbox(subject,school,revision)
    SELECT NEW.subject,school,NEW.revision FROM membership_index WHERE subject=NEW.subject
    ON CONFLICT(subject,school) DO UPDATE SET revision=excluded.revision;
END;
CREATE INDEX IF NOT EXISTS tenant_owner ON tenants(json_extract(doc,'$.ownerSubjectId'));

-- Reverse lookups for tenant, support case and operator writes.
CREATE INDEX IF NOT EXISTS support_grants_by_operator ON support_grants(operator_id,revoked_at);
CREATE INDEX IF NOT EXISTS support_grants_by_case ON support_grants(case_id) WHERE case_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS administrative_invitations_by_school ON administrative_invitations(school,created DESC,id) WHERE school IS NOT NULL;

-- School-scoped pages and chronological administrative feeds.
CREATE INDEX IF NOT EXISTS organization_time ON organizations(json_extract(doc,'$.createdAt') DESC,id);
CREATE INDEX IF NOT EXISTS operators_by_email ON operators(lower(json_extract(doc,'$.email')));
CREATE INDEX IF NOT EXISTS tenants_by_state ON tenants(active,name_key,id);
CREATE INDEX IF NOT EXISTS membership_by_school ON membership_index(school);
CREATE INDEX IF NOT EXISTS routes_by_school ON profile_routes(school);
CREATE INDEX IF NOT EXISTS integrations_by_school_time ON integrations(school,created DESC,id);
CREATE INDEX IF NOT EXISTS invitations_by_kind_time ON administrative_invitations(kind,created DESC,id);
CREATE INDEX IF NOT EXISTS support_status ON support_cases(status);
CREATE INDEX IF NOT EXISTS support_case_feed ON support_cases(created_at DESC,id) WHERE doc IS NOT NULL;
CREATE INDEX IF NOT EXISTS support_grant_feed ON support_grants(created_at DESC,id) WHERE doc IS NOT NULL;

-- Job counts and pages exclude successful school jobs. Match the view's
-- eligibility conditions so old successes never populate these indexes.
CREATE INDEX IF NOT EXISTS failed_school_jobs ON platform_jobs(school,updated_at DESC,id)
 WHERE school IS NOT NULL AND status IN ('failed','dead');
CREATE INDEX IF NOT EXISTS diagnostic_job_feed ON platform_jobs(updated_at DESC,id)
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE INDEX IF NOT EXISTS activity_by_school ON platform_audit(school,created_at DESC,id);
CREATE INDEX IF NOT EXISTS activity_by_actor ON platform_audit(actor,created_at DESC,id);
CREATE INDEX IF NOT EXISTS activity_by_action ON platform_audit(action,created_at DESC,id);
CREATE INDEX IF NOT EXISTS activity_by_outcome ON platform_audit(outcome,created_at DESC,id);
CREATE INDEX IF NOT EXISTS activity_by_instant ON platform_audit(julianday(created_at));

-- Only the subset exposed by diagnostic_jobs needs secondary filters.
CREATE INDEX IF NOT EXISTS diagnostic_kind ON platform_jobs(kind,updated_at DESC,id)
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE INDEX IF NOT EXISTS diagnostic_status ON platform_jobs(status,updated_at DESC,id)
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE INDEX IF NOT EXISTS diagnostic_failure ON platform_jobs(failure_code,updated_at DESC,id)
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE INDEX IF NOT EXISTS diagnostic_instant ON platform_jobs(julianday(updated_at))
 WHERE (school IS NOT NULL AND status IN ('failed','dead')) OR (school IS NULL AND status IN ('pending','uncertain'));
CREATE INDEX IF NOT EXISTS language_by_school ON language_outbox(school);
