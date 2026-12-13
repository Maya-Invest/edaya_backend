CREATE TABLE IF NOT EXISTS ownership_receipts (
    request_id TEXT NOT NULL,subject TEXT NOT NULL,digest TEXT NOT NULL,decision TEXT NOT NULL,
    PRIMARY KEY(subject,request_id)
);
CREATE TABLE IF NOT EXISTS profile_invitations(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    kind TEXT GENERATED ALWAYS AS (doc->>'$.kind') STORED NOT NULL,
    target TEXT GENERATED ALWAYS AS (doc->>'$.targetId') STORED NOT NULL,
    status TEXT GENERATED ALWAYS AS (doc->>'$.status') STORED NOT NULL,
    digest TEXT NOT NULL UNIQUE, envelope TEXT, contact TEXT NOT NULL,revision INTEGER NOT NULL DEFAULT 1,
    dirty INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS invitation_locales(
    id TEXT PRIMARY KEY REFERENCES profile_invitations(id) ON DELETE CASCADE,
    locale TEXT NOT NULL CHECK(locale IN ('fr','en'))
);
CREATE UNIQUE INDEX IF NOT EXISTS pending_profile_invitation ON profile_invitations(kind,target) WHERE status='pending';
CREATE INDEX IF NOT EXISTS invitation_target ON profile_invitations(kind,target);
CREATE INDEX IF NOT EXISTS invitation_dirty ON profile_invitations(dirty);
CREATE TABLE IF NOT EXISTS school_origin(slot INTEGER PRIMARY KEY CHECK(slot=1), reservation TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS provisioning_receipts(
    subject TEXT NOT NULL,request TEXT NOT NULL,digest TEXT NOT NULL,result TEXT NOT NULL CHECK(json_valid(result)),
    PRIMARY KEY(subject,request)
);
