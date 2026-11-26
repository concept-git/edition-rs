ALTER TABLE identity.users
    ADD COLUMN failed_attempts integer NOT NULL DEFAULT 0,
    ADD CONSTRAINT users_failed_attempts_nonnegative CHECK (failed_attempts >= 0);

ALTER TABLE identity.tenants
    ADD COLUMN frozen_at timestamptz;
