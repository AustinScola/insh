//! The database schema.
//!
//! This is written by hand rather than generated with `diesel print-schema` so that building inshd
//! never requires a running database. It must be kept in sync with the migrations.
#![allow(missing_docs, clippy::missing_docs_in_private_items)]

diesel::table! {
    use diesel::sql_types::*;
    use pgvector::sql_types::Vector;

    chat_messages (id) {
        id -> Int8,
        chat_id -> Int8,
        role -> Text,
        content -> Text,
        created -> Timestamptz,
        embedding -> Nullable<Vector>,
        embedding_model -> Nullable<Text>,
    }
}

diesel::table! {
    chats (id) {
        id -> Int8,
        title -> Text,
        dir -> Text,
        created -> Timestamptz,
        updated -> Timestamptz,
        parent -> Nullable<Int8>,
        origin -> Nullable<Text>,
        effort -> Nullable<Text>,
    }
}

diesel::table! {
    chat_turns (id) {
        id -> Int8,
        chat_id -> Int8,
        said_id -> Int8,
        model -> Text,
        instructions -> Nullable<Text>,
        tools -> Jsonb,
        error -> Nullable<Text>,
        started -> Timestamptz,
    }
}

diesel::table! {
    chat_rounds (id) {
        id -> Int8,
        turn_id -> Int8,
        tokens -> Nullable<Int8>,
        thinking_tokens -> Nullable<Int8>,
        duration_ms -> Int8,
        created -> Timestamptz,
        input_tokens -> Nullable<Int8>,
        cache_write_tokens -> Nullable<Int8>,
        cache_read_tokens -> Nullable<Int8>,
    }
}

diesel::table! {
    chat_texts (id) {
        id -> Int8,
        round_id -> Int8,
        position -> Int4,
        text -> Text,
    }
}

diesel::table! {
    chat_thoughts (id) {
        id -> Int8,
        round_id -> Int8,
        thinking -> Nullable<Text>,
        signature -> Nullable<Text>,
        redacted -> Nullable<Text>,
        position -> Int4,
    }
}

diesel::table! {
    chat_tool_calls (id) {
        id -> Int8,
        round_id -> Int8,
        call_id -> Text,
        name -> Text,
        input -> Jsonb,
        malformed -> Nullable<Text>,
        result -> Nullable<Text>,
        is_error -> Nullable<Bool>,
        duration_ms -> Nullable<Int8>,
        position -> Int4,
    }
}

diesel::table! {
    chat_server_tool_uses (id) {
        id -> Int8,
        round_id -> Int8,
        call_id -> Text,
        name -> Text,
        input -> Jsonb,
        result -> Jsonb,
        position -> Int4,
    }
}

diesel::joinable!(chat_messages -> chats (chat_id));
diesel::joinable!(chat_turns -> chats (chat_id));
diesel::joinable!(chat_rounds -> chat_turns (turn_id));
diesel::joinable!(chat_texts -> chat_rounds (round_id));
diesel::joinable!(chat_thoughts -> chat_rounds (round_id));
diesel::joinable!(chat_tool_calls -> chat_rounds (round_id));
diesel::joinable!(chat_server_tool_uses -> chat_rounds (round_id));
diesel::allow_tables_to_appear_in_same_query!(
    chat_messages,
    chat_rounds,
    chat_server_tool_uses,
    chat_texts,
    chat_thoughts,
    chat_tool_calls,
    chat_turns,
    chats
);

diesel::table! {
    command_history (id) {
        id -> Int8,
        command -> Text,
        last_run -> Timestamptz,
    }
}

diesel::table! {
    dir_history (id) {
        id -> Int8,
        path -> Text,
        last_visited -> Timestamptz,
    }
}

diesel::table! {
    find_history (id) {
        id -> Int8,
        pattern -> Text,
        last_found -> Timestamptz,
    }
}

diesel::table! {
    search_history (id) {
        id -> Int8,
        phrase -> Text,
        last_searched -> Timestamptz,
    }
}
