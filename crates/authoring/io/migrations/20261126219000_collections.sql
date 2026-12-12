-- Tags and collections belong to one space. A tag can be attached only to a
-- page in that same space, so the page is in the caller's tenant. Collections
-- nest at most 3 levels. There are no foreign keys inside authoring.

CREATE TABLE authoring.tags (
    tag_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT tags_name_unique UNIQUE (tenant_id, space_id, name),
    CHECK (char_length(name) BETWEEN 1 AND 120)
);

ALTER TABLE authoring.tags ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.tags FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.tags
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE authoring.page_tags (
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    page_id uuid NOT NULL,
    tag_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (page_id, tag_id)
);

ALTER TABLE authoring.page_tags ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.page_tags FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.page_tags
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE authoring.collections (
    collection_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    parent_id uuid,
    name text NOT NULL,
    depth integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT collections_depth_max CHECK (depth BETWEEN 1 AND 3),
    CONSTRAINT collections_root_depth CHECK (
        (parent_id IS NULL AND depth = 1) OR (parent_id IS NOT NULL AND depth > 1)
    ),
    CONSTRAINT collections_not_own_parent CHECK (parent_id IS DISTINCT FROM collection_id),
    CHECK (char_length(name) BETWEEN 1 AND 120)
);

ALTER TABLE authoring.collections ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.collections FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.collections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE authoring.collection_nodes (
    node_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    collection_id uuid NOT NULL,
    page_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT collection_nodes_member_unique UNIQUE (collection_id, page_id)
);

ALTER TABLE authoring.collection_nodes ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.collection_nodes FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.collection_nodes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
