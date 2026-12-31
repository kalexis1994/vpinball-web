ALTER TABLE player_profile ADD COLUMN badge TEXT NOT NULL DEFAULT 'bolt'
    CHECK (badge IN ('bolt', 'robot', 'heart', 'ship'));
