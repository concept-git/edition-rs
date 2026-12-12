CREATE SCHEMA IF NOT EXISTS authoring;

-- tenant_id is the caller's tenant. It is not a foreign key into identity.
CREATE TABLE authoring.spaces (
    space_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    name text NOT NULL,
    kind text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (kind IN ('authored', 'synced'))
);

ALTER TABLE authoring.spaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.spaces FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.spaces
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
