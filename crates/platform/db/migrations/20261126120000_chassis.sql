CREATE SCHEMA IF NOT EXISTS chassis;

CREATE TABLE chassis.idempotency_keys (
    tenant_id uuid NOT NULL,
    idempotency_key text NOT NULL,
    fingerprint bytea NOT NULL,
    body bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, idempotency_key)
);

ALTER TABLE chassis.idempotency_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE chassis.idempotency_keys FORCE ROW LEVEL SECURITY;

-- A custom GUC resets to '' when the transaction ends. NULLIF keeps that
-- pooled connection from casting '' to uuid and from seeing every tenant.
CREATE POLICY tenant_isolation ON chassis.idempotency_keys
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE chassis.outbox (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    topic text NOT NULL,
    payload bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    claimed_until timestamptz,
    claim_token uuid,
    finished_at timestamptz
);

ALTER TABLE chassis.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE chassis.outbox FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON chassis.outbox
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
