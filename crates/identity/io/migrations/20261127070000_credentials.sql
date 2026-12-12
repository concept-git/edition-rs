-- A management or API credential. The bearer is opaque; only its hash is stored.
-- bearer_lookup finds the row before the request knows the tenant.
-- space_id has no foreign key: a space lives in another schema.

CREATE TABLE identity.credentials (
    token_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    user_id uuid REFERENCES identity.users (user_id),
    space_id uuid,
    kind text NOT NULL,
    token_hash bytea NOT NULL UNIQUE,
    scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz,
    CONSTRAINT credentials_kind CHECK (kind IN ('management', 'api')),
    CONSTRAINT credentials_management CHECK (
        kind <> 'management' OR (
            user_id IS NOT NULL
            AND space_id IS NULL
            AND scopes <@ ARRAY['identity', 'content', 'release', 'delivery', 'audit']::text[]
        )
    ),
    CONSTRAINT credentials_api CHECK (
        kind <> 'api' OR (
            space_id IS NOT NULL
            AND cardinality(scopes) > 0
            AND scopes <@ ARRAY['read', 'write', 'publish']::text[]
        )
    )
);

ALTER TABLE identity.credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.credentials FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.credentials
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE POLICY bearer_lookup ON identity.credentials
    FOR SELECT
    USING (
        current_setting('app.token_hash', true) IS NOT NULL
        AND token_hash = decode(current_setting('app.token_hash', true), 'hex')
    );

DROP TABLE identity.machine_tokens;
