CREATE SCHEMA IF NOT EXISTS release;

-- A release stores content hashes, not page bytes. space_id and release_id
-- point at other modules. There is no foreign key across schemas.
-- current_releases.space_id is the primary key, so a space has one current release.

CREATE TABLE release.releases (
    release_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    sequence bigint NOT NULL,
    pages jsonb NOT NULL,
    toc jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT releases_space_sequence_unique UNIQUE (tenant_id, space_id, sequence),
    CHECK (sequence >= 1),
    CHECK (jsonb_typeof(pages) = 'array'),
    CHECK (jsonb_typeof(toc) = 'array')
);

ALTER TABLE release.releases ENABLE ROW LEVEL SECURITY;
ALTER TABLE release.releases FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON release.releases
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE release.current_releases (
    space_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    release_id uuid NOT NULL
);

ALTER TABLE release.current_releases ENABLE ROW LEVEL SECURITY;
ALTER TABLE release.current_releases FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON release.current_releases
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
