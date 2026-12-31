-- Persist the outbox and the ticket in a single conditional UPDATE. The queue
-- carries only job_id. Raw inputs and untrusted claims are cleared on completion.
ALTER TABLE ranked_game ADD COLUMN job_id TEXT;
ALTER TABLE ranked_game ADD COLUMN submitted INTEGER;
ALTER TABLE ranked_game ADD COLUMN inputs TEXT;
ALTER TABLE ranked_game ADD COLUMN claimed_score INTEGER;
ALTER TABLE ranked_game ADD COLUMN claimed_duration_ms INTEGER;
ALTER TABLE ranked_game ADD COLUMN lease_until INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ranked_game ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ranked_game ADD COLUMN verification_failed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ranked_game ADD COLUMN review_reason TEXT;
ALTER TABLE ranked_game ADD COLUMN released_at INTEGER;
CREATE UNIQUE INDEX ranked_job_id ON ranked_game(job_id) WHERE job_id IS NOT NULL;
CREATE INDEX ranked_pending ON ranked_game(lease_until, submitted) WHERE status = 'verifying';
