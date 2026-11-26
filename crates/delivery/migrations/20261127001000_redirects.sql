-- A reader redirect for a committed page path change. source_id is the
-- outbox fact. space_id and page_id point at authoring without a foreign key.

CREATE TABLE delivery.redirects (
    redirect_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    space_id uuid NOT NULL,
    page_id uuid NOT NULL,
    from_path text NOT NULL,
    to_path text NOT NULL,
    source_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT redirects_source_unique UNIQUE (source_id),
    CONSTRAINT redirects_from_unique UNIQUE (tenant_id, space_id, from_path),
    CHECK (from_path <> to_path),
    CHECK (char_length(from_path) BETWEEN 1 AND 512),
    CHECK (char_length(to_path) BETWEEN 1 AND 512)
);

ALTER TABLE delivery.redirects ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery.redirects FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON delivery.redirects
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
