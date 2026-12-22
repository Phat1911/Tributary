-- A-136 A-137 R35: persist each lease's latest forwarded sign of life.
ALTER TABLE quota_reservation_leases ADD COLUMN last_renewed_at BIGINT NOT NULL DEFAULT 0;
ALTER TABLE depositor_reservation_leases ADD COLUMN last_renewed_at BIGINT NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_quota_reservation_leases_renewed
    ON quota_reservation_leases (last_renewed_at);
CREATE INDEX IF NOT EXISTS idx_depositor_reservation_leases_renewed
    ON depositor_reservation_leases (last_renewed_at);
