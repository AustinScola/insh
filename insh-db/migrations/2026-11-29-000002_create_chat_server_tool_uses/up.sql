-- The tools the engine used itself in a round, like searching for the tools which were deferred,
-- each along with the block which came of it, exactly as the engine sent it.
CREATE TABLE IF NOT EXISTS chat_server_tool_uses (
    id       BIGSERIAL PRIMARY KEY,
    round_id BIGINT    NOT NULL REFERENCES chat_rounds (id) ON DELETE CASCADE,
    call_id  TEXT      NOT NULL,
    name     TEXT      NOT NULL,
    input    JSONB     NOT NULL,
    result   JSONB     NOT NULL
);

CREATE INDEX IF NOT EXISTS chat_server_tool_uses_round ON chat_server_tool_uses (round_id, id);
