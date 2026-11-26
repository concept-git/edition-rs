-- One revocable machine token per row. The bearer is opaque; only its hash
-- is stored. bearer_lookup finds the row before the request knows the tenant.
CREATE TABLE identity.machine_tokens (
    token_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    user_id uuid NOT NULL REFERENCES identity.users (user_id) ON DELETE CASCADE,
    token_hash bytea NOT NULL UNIQUE,
    scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz,
    CONSTRAINT machine_token_scopes_known CHECK (
        scopes <@ ARRAY['identity', 'content', 'release', 'delivery', 'audit']::text[]
    )
);

ALTER TABLE identity.machine_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.machine_tokens FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.machine_tokens
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE POLICY bearer_lookup ON identity.machine_tokens
    FOR SELECT
    USING (
        current_setting('app.token_hash', true) IS NOT NULL
        AND token_hash = decode(current_setting('app.token_hash', true), 'hex')
    );
