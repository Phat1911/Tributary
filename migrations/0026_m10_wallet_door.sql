ALTER TABLE users ADD COLUMN renter_wallet TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS idx_users_renter_wallet
    ON users (renter_wallet) WHERE renter_wallet IS NOT NULL;

CREATE TABLE IF NOT EXISTS wallet_challenges (
    user_id TEXT PRIMARY KEY,
    message TEXT NOT NULL,
    expires_at BIGINT NOT NULL
);

ALTER TABLE usage_events ADD COLUMN renter_wallet TEXT;

CREATE INDEX IF NOT EXISTS idx_usage_events_renter_wallet
    ON usage_events (renter_wallet);
