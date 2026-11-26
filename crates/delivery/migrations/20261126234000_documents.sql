-- documents is the read model of one published page on a site.
-- projections names the release whose documents are complete and served.
-- Both rows are written in one delivery transaction, after the release
-- pointer has already committed. space_id and release_id point at other
-- modules. There is no foreign key across schemas.

CREATE TABLE delivery.projections (
    site_id uuid NOT NULL REFERENCES delivery.sites (site_id),
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    release_id uuid NOT NULL,
    PRIMARY KEY (site_id, space_id)
);

ALTER TABLE delivery.projections ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.projections FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.projections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE delivery.documents (
    document_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    site_id uuid NOT NULL REFERENCES delivery.sites (site_id),
    space_id uuid NOT NULL,
    release_id uuid NOT NULL,
    path text NOT NULL,
    format text NOT NULL,
    revision bigint NOT NULL,
    content_hash text NOT NULL,
    trashed boolean NOT NULL,
    CONSTRAINT documents_site_release_path UNIQUE (site_id, release_id, path),
    CHECK (path <> ''),
    CHECK (format <> ''),
    CHECK (content_hash <> '')
);

ALTER TABLE delivery.documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.documents FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.documents
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
