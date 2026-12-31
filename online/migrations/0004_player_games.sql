-- Private observations from the player's device. Never use for competitive rankings.
CREATE TABLE player_game (
    user_id TEXT NOT NULL REFERENCES user(id) ON DELETE CASCADE,
    game_id TEXT NOT NULL,
    table_key TEXT NOT NULL,
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 100),
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 1 AND 86400000),
    outcome TEXT NOT NULL CHECK (outcome IN ('finished', 'quit', 'session')),
    score INTEGER CHECK (score IS NULL OR (outcome = 'finished' AND score BETWEEN 1 AND 9007199254740991)),
    ended_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (user_id, game_id)
);
CREATE INDEX player_history ON player_game(user_id, ended_at DESC);
CREATE INDEX player_bests ON player_game(user_id, table_key, score DESC);
