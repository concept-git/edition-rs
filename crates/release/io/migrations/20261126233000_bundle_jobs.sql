-- Import and export jobs. The manifest and page bytes live in object storage.
-- manifest_hash is the hash of the manifest. release_id is set once, so a
-- retry of the same import cannot publish a second release.

CREATE TABLE release.import_jobs (
    import_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    status text NOT NULL,
    manifest_hash text NOT NULL,
    release_id uuid,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (status IN ('pending', 'failed', 'succeeded')),
    CHECK (char_length(manifest_hash) = 64),
    CHECK (manifest_hash = lower(manifest_hash))
);

ALTER TABLE release.import_jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE release.import_jobs FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON release.import_jobs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE release.export_jobs (
    export_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    status text NOT NULL,
    manifest_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (status IN ('pending', 'failed', 'succeeded')),
    CHECK (char_length(manifest_hash) = 64),
    CHECK (manifest_hash = lower(manifest_hash))
);

ALTER TABLE release.export_jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE release.export_jobs FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON release.export_jobs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
