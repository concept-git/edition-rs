CREATE TABLE identity.teams (
    team_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, name)
);

ALTER TABLE identity.teams ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.teams FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.teams
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE identity.memberships (
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    team_id uuid NOT NULL REFERENCES identity.teams (team_id),
    user_id uuid NOT NULL REFERENCES identity.users (user_id),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (team_id, user_id)
);

ALTER TABLE identity.memberships ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.memberships FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.memberships
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE identity.invitations (
    invitation_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES identity.tenants (tenant_id),
    team_id uuid NOT NULL REFERENCES identity.teams (team_id),
    email text NOT NULL,
    token_hash bytea NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    accepted_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE identity.invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.invitations FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON identity.invitations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE identity.users
    ADD CONSTRAINT users_role_known CHECK (role IN ('owner', 'member'));
