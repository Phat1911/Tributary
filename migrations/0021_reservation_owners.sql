-- A-117 R25: separate in-flight capacity and release leases by instance and boot.
ALTER TABLE depositor_bucket_positions ADD COLUMN reserved_micros BIGINT NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS quota_reservation_leases (
    id TEXT PRIMARY KEY,
    instance_id TEXT NOT NULL,
    owner TEXT NOT NULL,
    subject_kind TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    period TEXT NOT NULL,
    window_start BIGINT NOT NULL,
    est_tokens BIGINT NOT NULL,
    est_requests BIGINT NOT NULL,
    created_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quota_reservation_leases_instance
    ON quota_reservation_leases (instance_id);
CREATE INDEX IF NOT EXISTS idx_quota_reservation_leases_owner
    ON quota_reservation_leases (owner);

CREATE TABLE IF NOT EXISTS depositor_reservation_leases (
    id TEXT PRIMARY KEY,
    instance_id TEXT NOT NULL,
    owner TEXT NOT NULL,
    provider_key_id TEXT NOT NULL,
    pool_id TEXT NOT NULL,
    depositor_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    model_family TEXT NOT NULL,
    estimate_micros BIGINT NOT NULL,
    created_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_depositor_reservation_leases_instance
    ON depositor_reservation_leases (instance_id);
CREATE INDEX IF NOT EXISTS idx_depositor_reservation_leases_owner
    ON depositor_reservation_leases (owner);
