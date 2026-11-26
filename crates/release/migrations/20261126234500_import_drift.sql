-- The last successful import is the baseline. seen_drift is a later page save.
-- confirmed_drift covers only that seen value, not a hotfix that comes after it.

CREATE TABLE release.import_drift (
    space_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    seen_drift uuid,
    confirmed_drift uuid,
    CHECK (confirmed_drift IS NULL OR seen_drift IS NOT NULL)
);

ALTER TABLE release.import_drift ENABLE ROW LEVEL SECURITY;
ALTER TABLE release.import_drift FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON release.import_drift
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
