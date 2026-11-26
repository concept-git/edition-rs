CREATE SCHEMA IF NOT EXISTS audit;

-- source_id is an outbox id. user_id is an identity id. No foreign key
-- crosses the schema boundary.
CREATE TABLE audit.events (
    event_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    source_id uuid NOT NULL,
    topic text NOT NULL,
    fact text NOT NULL,
    occurred_at timestamptz NOT NULL,
    UNIQUE (tenant_id, source_id)
);

ALTER TABLE audit.events ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit.events FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON audit.events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- email_hash matches a later fact without keeping the address.
CREATE TABLE audit.tombstones (
    tenant_id uuid NOT NULL,
    user_id uuid NOT NULL,
    email_hash text NOT NULL,
    erased_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, user_id)
);

ALTER TABLE audit.tombstones ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit.tombstones FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON audit.tombstones
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE audit.exports (
    export_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    status text NOT NULL,
    body text,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    finished_at timestamptz,
    CHECK (status IN ('pending', 'complete')),
    CHECK (
        (status = 'pending' AND body IS NULL AND finished_at IS NULL)
        OR (status = 'complete' AND body IS NOT NULL AND finished_at IS NOT NULL)
    )
);

ALTER TABLE audit.exports ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit.exports FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON audit.exports
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
