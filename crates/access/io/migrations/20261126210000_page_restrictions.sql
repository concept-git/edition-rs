-- page_id and user_id are identifiers from other modules. No foreign key
-- crosses the schema boundary. Rows narrow who may read that page.
-- No rows means the space grant still covers the page.

CREATE TABLE access.page_restrictions (
    restriction_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    page_id uuid NOT NULL,
    user_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, space_id, page_id, user_id)
);

ALTER TABLE access.page_restrictions ENABLE ROW LEVEL SECURITY;
ALTER TABLE access.page_restrictions FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON access.page_restrictions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
