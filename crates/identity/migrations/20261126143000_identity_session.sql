CREATE SCHEMA IF NOT EXISTS identity;

CREATE TABLE identity.tenants (
    tenant_id uuid PRIMARY KEY,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE identity.tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.tenants FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.tenants
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE identity.users (
    user_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    email text NOT NULL,
    password_hash text NOT NULL,
    role text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, email)
);

ALTER TABLE identity.users ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.users FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.users
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE identity.sessions (
    session_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    user_id uuid NOT NULL REFERENCES identity.users (user_id),
    token_hash bytea NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz
);

ALTER TABLE identity.sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.sessions FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.sessions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The bearer token is opaque. Its hash selects one session before the
-- request knows which tenant to pass to chassis::begin.
CREATE POLICY bearer_lookup ON identity.sessions
    FOR SELECT
    USING (
        current_setting('app.token_hash', true) IS NOT NULL
        AND token_hash = decode(current_setting('app.token_hash', true), 'hex')
    );

-- The idempotency key locates the tenant from the first register so a
-- replay can open that tenant and read the chassis idempotency body.
CREATE TABLE identity.registration_claims (
    idempotency_key text PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE identity.registration_claims ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.registration_claims FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.registration_claims
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE POLICY claim_by_key ON identity.registration_claims
    FOR SELECT
    USING (idempotency_key = current_setting('app.idempotency_key', true));
