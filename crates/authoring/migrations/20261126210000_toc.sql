-- page_id is an authoring page in the same space. parent_id is another toc
-- node, or null for a root. Neither is a foreign key.

CREATE TABLE authoring.toc_nodes (
    node_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    page_id uuid NOT NULL,
    parent_id uuid,
    position integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (position >= 0)
);

ALTER TABLE authoring.toc_nodes ENABLE ROW LEVEL SECURITY;
ALTER TABLE authoring.toc_nodes FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON authoring.toc_nodes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
