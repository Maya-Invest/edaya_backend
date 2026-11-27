CREATE TABLE identity.invitation_redemption (id text PRIMARY KEY, expires_at bigint NOT NULL, data jsonb NOT NULL);
