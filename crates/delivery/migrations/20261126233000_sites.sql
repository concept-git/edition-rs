CREATE SCHEMA IF NOT EXISTS delivery;

-- A site and its mount live in this schema. space_id points at authoring
-- without a foreign key. The current release is read through that module.

CREATE TABLE delivery.sites (
    site_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    slug text NOT NULL,
    hostname text NOT NULL,
    visibility text NOT NULL DEFAULT 'private',
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT sites_slug_unique UNIQUE (slug),
    CONSTRAINT sites_hostname_unique UNIQUE (hostname),
    CHECK (slug <> ''),
    CHECK (hostname <> ''),
    CHECK (visibility = 'private')
);

ALTER TABLE delivery.sites ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.sites FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.sites
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The Host header selects one site before the request knows the tenant.
CREATE POLICY host_lookup ON delivery.sites
    FOR SELECT
    USING (
        current_setting('app.site_host', true) <> ''
        AND hostname = current_setting('app.site_host', true)
    );

CREATE TABLE delivery.mounts (
    mount_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    site_id uuid NOT NULL REFERENCES delivery.sites (site_id),
    space_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT mounts_one_site UNIQUE (site_id)
);

ALTER TABLE delivery.mounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.mounts FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.mounts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
