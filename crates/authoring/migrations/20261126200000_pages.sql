-- space_id is the authoring space. It is not a foreign key: authoring has no
-- foreign keys, including inside the schema. page bytes live in object storage.

CREATE TABLE authoring.pages (
    page_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    path text NOT NULL,
    format text NOT NULL,
    revision bigint NOT NULL,
    content_hash text NOT NULL,
    trashed_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT pages_path_unique UNIQUE (tenant_id, space_id, path),
    CHECK (format IN ('markdown', 'html', 'text')),
    CHECK (revision >= 1),
    CHECK (char_length(path) BETWEEN 1 AND 512),
    CHECK (char_length(content_hash) = 64)
);

ALTER TABLE authoring.pages ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.pages FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.pages
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE authoring.revisions (
    revision_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    page_id uuid NOT NULL,
    revision bigint NOT NULL,
    format text NOT NULL,
    content_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT revisions_page_revision_unique UNIQUE (page_id, revision),
    CHECK (format IN ('markdown', 'html', 'text')),
    CHECK (revision >= 1),
    CHECK (char_length(content_hash) = 64)
);

ALTER TABLE authoring.revisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.revisions FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.revisions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
