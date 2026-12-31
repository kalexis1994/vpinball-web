-- Count each eligible rival once directly from the index. Exclude scores
-- under review so gallery lookups need not load individual game records.
CREATE INDEX ranked_eligible_bests ON ranked_game(table_key, rules, user_id, score DESC)
  WHERE status = 'verified' AND (review_reason IS NULL OR released_at IS NOT NULL);
DROP INDEX ranked_bests;
