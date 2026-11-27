-- API credentials carry the name shown in the token list. The secret stays a hash.

ALTER TABLE identity.credentials
    ADD COLUMN name text;

ALTER TABLE identity.credentials
    ADD CONSTRAINT credentials_api_name CHECK (
        kind <> 'api' OR (name IS NOT NULL AND length(btrim(name)) > 0)
    );
