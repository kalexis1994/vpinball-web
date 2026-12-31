-- Only independently replayed games reach the leaderboard. Private history is separate.
CREATE TABLE ranked_game (
    ticket TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES player_profile(user_id) ON DELETE CASCADE,
    table_key TEXT NOT NULL,
    rules TEXT NOT NULL,
    seed INTEGER NOT NULL,
    issued INTEGER NOT NULL DEFAULT (unixepoch()),
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','verifying','verified','rejected')),
    score INTEGER,
    duration_ms INTEGER,
    CHECK (status <> 'verified' OR (score IS NOT NULL AND score > 0 AND duration_ms IS NOT NULL AND duration_ms > 0))
);
CREATE INDEX ranked_bests ON ranked_game(table_key, rules, user_id, score DESC) WHERE status = 'verified';
CREATE INDEX ranked_recent ON ranked_game(user_id, issued DESC);
