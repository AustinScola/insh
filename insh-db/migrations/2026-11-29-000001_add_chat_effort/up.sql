-- How hard the inference engine thinks in a chat ('low', 'medium' or 'high'), or nothing for however
-- hard it is configured to.
ALTER TABLE chats ADD COLUMN IF NOT EXISTS effort TEXT;
