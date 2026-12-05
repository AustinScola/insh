-- How many tokens of what was sent each round were read without the cache, written to it, and read
-- from it, which along with what was written is everything a round is billed for.
ALTER TABLE chat_rounds ADD COLUMN IF NOT EXISTS input_tokens BIGINT;
ALTER TABLE chat_rounds ADD COLUMN IF NOT EXISTS cache_write_tokens BIGINT;
ALTER TABLE chat_rounds ADD COLUMN IF NOT EXISTS cache_read_tokens BIGINT;
