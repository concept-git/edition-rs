-- A custom hostname is not the primary hostname until DNS and the certificate
-- have both passed. platform_hostname stays the name assigned at creation so
-- the DNS check still has a target after the primary hostname changes.

ALTER TABLE delivery.sites
    ADD COLUMN platform_hostname text;

-- The table owner is subject to FORCE ROW LEVEL SECURITY, so the backfill
-- has to step outside the policy, then put it back.
ALTER TABLE delivery.sites NO FORCE ROW LEVEL SECURITY;
ALTER TABLE delivery.sites DISABLE ROW LEVEL SECURITY;

UPDATE delivery.sites
SET platform_hostname = hostname
WHERE platform_hostname IS NULL;

ALTER TABLE delivery.sites ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.sites FORCE ROW LEVEL SECURITY;

ALTER TABLE delivery.sites
    ALTER COLUMN platform_hostname SET NOT NULL;

ALTER TABLE delivery.sites
    ADD CONSTRAINT sites_platform_hostname_not_blank CHECK (platform_hostname <> '');

ALTER TABLE delivery.sites
    ADD CONSTRAINT sites_platform_hostname_unique UNIQUE (platform_hostname);

CREATE TABLE delivery.domains (
    domain_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    site_id uuid NOT NULL REFERENCES delivery.sites (site_id),
    hostname text NOT NULL,
    dns text NOT NULL DEFAULT 'pending',
    certificate text NOT NULL DEFAULT 'pending',
    is_primary boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT domains_hostname_unique UNIQUE (hostname),
    CHECK (hostname <> ''),
    CHECK (dns IN ('pending', 'passed', 'failed')),
    CHECK (certificate IN ('pending', 'passed', 'failed')),
    CHECK (is_primary = false OR (dns = 'passed' AND certificate = 'passed'))
);

CREATE UNIQUE INDEX domains_one_primary
    ON delivery.domains (site_id)
    WHERE is_primary;

ALTER TABLE delivery.domains ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.domains FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.domains
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
