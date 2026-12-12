ALTER TABLE chat_rounds ADD COLUMN content TEXT NOT NULL DEFAULT '';

UPDATE chat_rounds
SET content = said.text
FROM (
    SELECT round_id, STRING_AGG(text, '' ORDER BY position, id) AS text
    FROM chat_texts
    GROUP BY round_id
) AS said
WHERE chat_rounds.id = said.round_id;

DROP TABLE chat_texts;

ALTER TABLE chat_tool_calls DROP COLUMN position;
ALTER TABLE chat_server_tool_uses DROP COLUMN position;
ALTER TABLE chat_thoughts DROP COLUMN position;
