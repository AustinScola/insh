-- A reply is sent back to the inference engine in the blocks it came in, in the order it sent
-- them, which it checks what it thought against, so where each block was in the reply is kept.
ALTER TABLE chat_thoughts ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
ALTER TABLE chat_server_tool_uses ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
ALTER TABLE chat_tool_calls ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

-- The text of a round was a column of the round, and is a block of its own now, since a reply can
-- have text in more than one place.
CREATE TABLE IF NOT EXISTS chat_texts (
    id       BIGSERIAL PRIMARY KEY,
    round_id BIGINT    NOT NULL REFERENCES chat_rounds (id) ON DELETE CASCADE,
    position INTEGER   NOT NULL,
    text     TEXT      NOT NULL
);

CREATE INDEX IF NOT EXISTS chat_texts_round ON chat_texts (round_id, id);

-- The rounds from before this was kept are put in the order they used to be sent in: what was
-- thought, then the tools the engine used itself, then the text, then the tools it asked for.
UPDATE chat_thoughts
SET position = ordered.position
FROM (
    SELECT id, (ROW_NUMBER() OVER (PARTITION BY round_id ORDER BY id) - 1) AS position
    FROM chat_thoughts
) AS ordered
WHERE chat_thoughts.id = ordered.id;

UPDATE chat_server_tool_uses
SET position = ordered.position
FROM (
    SELECT u.id,
           (SELECT COUNT(*) FROM chat_thoughts t WHERE t.round_id = u.round_id)
               + (ROW_NUMBER() OVER (PARTITION BY u.round_id ORDER BY u.id) - 1) AS position
    FROM chat_server_tool_uses u
) AS ordered
WHERE chat_server_tool_uses.id = ordered.id;

INSERT INTO chat_texts (round_id, position, text)
SELECT r.id,
       (SELECT COUNT(*) FROM chat_thoughts t WHERE t.round_id = r.id)
           + (SELECT COUNT(*) FROM chat_server_tool_uses u WHERE u.round_id = r.id),
       r.content
FROM chat_rounds r
WHERE r.content <> '';

UPDATE chat_tool_calls
SET position = ordered.position
FROM (
    SELECT c.id,
           (SELECT COUNT(*) FROM chat_thoughts t WHERE t.round_id = c.round_id)
               + (SELECT COUNT(*) FROM chat_server_tool_uses u WHERE u.round_id = c.round_id)
               + (SELECT COUNT(*) FROM chat_texts x WHERE x.round_id = c.round_id)
               + (ROW_NUMBER() OVER (PARTITION BY c.round_id ORDER BY c.id) - 1) AS position
    FROM chat_tool_calls c
) AS ordered
WHERE chat_tool_calls.id = ordered.id;

ALTER TABLE chat_rounds DROP COLUMN content;
