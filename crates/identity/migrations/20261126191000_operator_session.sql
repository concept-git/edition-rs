-- Operators are not tenant members and are never created by registration.
-- The exchange sets app.operator_session so the insert is allowed. Later
-- requests select the row by token hash, the same way a member session is found.
CREATE TABLE identity.operator_sessions (
    session_id uuid PRIMARY KEY,
    token_hash bytea NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz
);

ALTER TABLE identity.operator_sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity.operator_sessions FORCE ROW LEVEL SECURITY;

CREATE POLICY bearer_lookup ON identity.operator_sessions
    FOR SELECT
    USING (
        current_setting('app.token_hash', true) IS NOT NULL
        AND token_hash = decode(current_setting('app.token_hash', true), 'hex')
    );

CREATE POLICY operator_exchange ON identity.operator_sessions
    USING (current_setting('app.operator_session', true) = 'on')
    WITH CHECK (current_setting('app.operator_session', true) = 'on');
