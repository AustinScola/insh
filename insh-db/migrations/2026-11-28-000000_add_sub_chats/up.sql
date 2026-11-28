-- A sub chat is the chat of an agent which another agent started. It goes along with the chat it
-- was started from, and is left out of the history, which lists only the chats people started.
ALTER TABLE chats ADD COLUMN IF NOT EXISTS parent BIGINT REFERENCES chats (id) ON DELETE CASCADE;

-- Whether the person asked for a sub chat ('user') or the agent which started it decided to
-- ('inshie'). It is nothing for a chat which is not a sub chat.
ALTER TABLE chats ADD COLUMN IF NOT EXISTS origin TEXT;

-- The sub chats of a chat are looked up by the chat they were started from.
CREATE INDEX IF NOT EXISTS chats_parent ON chats (parent);
