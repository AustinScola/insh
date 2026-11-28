-- Everything which went into and came out of each reply, kept so that conversations can be looked
-- back over to work out how to make them better. A turn is one reply, a round is one request to
-- the inference engine in it, and a reply takes as many rounds as it uses tools.
CREATE TABLE IF NOT EXISTS chat_turns (
    id           BIGSERIAL   PRIMARY KEY,
    chat_id      BIGINT      NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
    -- What was said which the turn is the reply to.
    said_id      BIGINT      NOT NULL REFERENCES chat_messages (id) ON DELETE CASCADE,
    model        TEXT        NOT NULL,
    instructions TEXT,
    -- The definitions of the tools the engine was told it could use.
    tools        JSONB       NOT NULL,
    -- What went wrong, when the reply did not finish.
    error        TEXT,
    started      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS chat_turns_chat ON chat_turns (chat_id, id);

CREATE TABLE IF NOT EXISTS chat_rounds (
    id              BIGSERIAL   PRIMARY KEY,
    turn_id         BIGINT      NOT NULL REFERENCES chat_turns (id) ON DELETE CASCADE,
    -- The text the engine wrote.
    content         TEXT        NOT NULL,
    tokens          BIGINT,
    thinking_tokens BIGINT,
    duration_ms     BIGINT      NOT NULL,
    created         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS chat_rounds_turn ON chat_rounds (turn_id, id);

-- What the engine thought before it wrote a round, which is either thinking which can be read,
-- along with what it is checked against, or thinking which was encrypted.
CREATE TABLE IF NOT EXISTS chat_thoughts (
    id        BIGSERIAL PRIMARY KEY,
    round_id  BIGINT    NOT NULL REFERENCES chat_rounds (id) ON DELETE CASCADE,
    thinking  TEXT,
    signature TEXT,
    redacted  TEXT
);

CREATE INDEX IF NOT EXISTS chat_thoughts_round ON chat_thoughts (round_id, id);

-- The tools the engine asked to use in a round, along with what came of each.
CREATE TABLE IF NOT EXISTS chat_tool_calls (
    id          BIGSERIAL PRIMARY KEY,
    round_id    BIGINT    NOT NULL REFERENCES chat_rounds (id) ON DELETE CASCADE,
    call_id     TEXT      NOT NULL,
    name        TEXT      NOT NULL,
    input       JSONB     NOT NULL,
    -- Why what the engine gave the tool could not be used, when it could not.
    malformed   TEXT,
    result      TEXT,
    is_error    BOOLEAN,
    duration_ms BIGINT
);

CREATE INDEX IF NOT EXISTS chat_tool_calls_round ON chat_tool_calls (round_id, id);
