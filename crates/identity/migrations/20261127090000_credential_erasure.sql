-- A revoked management credential can outlive its member. The issuer is
-- cleared only after revoked_at is set, and deleting the member then nulls it.
-- An API credential may already have a null issuer; its row stays.

ALTER TABLE identity.credentials DROP CONSTRAINT credentials_management;

ALTER TABLE identity.credentials ADD CONSTRAINT credentials_management CHECK (
    kind <> 'management'
    OR (
        space_id IS NULL
        AND scopes <@ ARRAY['identity', 'content', 'release', 'delivery', 'audit']::text[]
        AND (user_id IS NOT NULL OR revoked_at IS NOT NULL)
    )
);

ALTER TABLE identity.credentials DROP CONSTRAINT credentials_user_id_fkey;

ALTER TABLE identity.credentials
    ADD CONSTRAINT credentials_user_id_fkey
    FOREIGN KEY (user_id) REFERENCES identity.users (user_id)
    ON DELETE SET NULL;
