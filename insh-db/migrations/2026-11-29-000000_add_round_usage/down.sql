ALTER TABLE chat_rounds DROP COLUMN IF EXISTS cache_read_tokens;
ALTER TABLE chat_rounds DROP COLUMN IF EXISTS cache_write_tokens;
ALTER TABLE chat_rounds DROP COLUMN IF EXISTS input_tokens;
