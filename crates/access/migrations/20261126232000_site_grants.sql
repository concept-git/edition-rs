-- site_id and user_id are identifiers from other modules. No foreign key
-- crosses the schema boundary.

CREATE TABLE access.site_grants (
    grant_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    site_id uuid NOT NULL,
    user_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, site_id, user_id)
);

ALTER TABLE access.site_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE access.site_grants FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON access.site_grants
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
