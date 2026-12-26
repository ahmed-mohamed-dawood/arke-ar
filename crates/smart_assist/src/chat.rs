// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The conversation, and the two ways it is kept small.
//!
//! A function call's arguments and its answer are the biggest thing in a chat — a listing of
//! eighty files is thousands of tokens — and none of it is needed once the answer is written. So
//! after each tool round the JSON is replaced by one line ("[Proposed 18 actions in Downloads]"),
//! and a request carries only the newest messages. What is saved to disk, when the user asked for
//! that, is the last fifty messages inside 256 KB.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::gemini::Turn;
use crate::settings::{KEPT_BYTES, KEPT_MESSAGES, SENT_MESSAGES};

/// One piece of a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Piece {
    /// What the user or the model said in words.
    Text {
        /// What was said.
        text: String,
    },
    /// A tool the model asked for, with the arguments it gave.
    Call {
        /// The tool the model wants called.
        name: String,
        /// The arguments it gave, as it wrote them.
        args: Value,
    },
    /// What that tool answered, sent back to the model.
    Result {
        /// The tool's name, as the model gave it.
        name: Value,
        /// What the tool answered.
        answer: Value,
    },
}

/// One message: the user's, or the assistant's (text, calls, or the answers to those calls).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Whether the user said it, rather than the model.
    pub from_user: bool,
    /// The turn's pieces in the order they happened.
    pub pieces: Vec<Piece>,
    /// A one-line stand-in for what was cut out of this message ([`Conversation::prune`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The chat in memory.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    /// The turns, oldest first.
    pub messages: Vec<Message>,
}

impl Conversation {
    /// An empty conversation: nothing said yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing has been said yet.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The user's turn.
    pub fn push_user(&mut self, text: impl Into<String>) {
        self.messages.push(Message {
            from_user: true,
            pieces: vec![Piece::Text { text: text.into() }],
            note: None,
        });
    }

    /// What the model said, calls included.
    pub fn push_model(&mut self, turn: &Turn) {
        let mut pieces = Vec::new();
        if !turn.text.trim().is_empty() {
            pieces.push(Piece::Text {
                text: turn.text.clone(),
            });
        }
        for call in &turn.calls {
            pieces.push(Piece::Call {
                name: call.name.clone(),
                args: call.args.clone(),
            });
        }
        if pieces.is_empty() {
            return;
        }
        self.messages.push(Message {
            from_user: false,
            pieces,
            note: None,
        });
    }

    /// A tool's answer, as the model reads it next round.
    pub fn push_result(&mut self, name: &str, answer: Value) {
        self.messages.push(Message {
            from_user: false,
            pieces: vec![Piece::Result {
                name: Value::String(name.to_owned()),
                answer,
            }],
            note: None,
        });
    }

    /// Replaces the calls and their answers with a one-line note, once the answer they led to is
    /// written. Returns how many messages were folded.
    pub fn prune(&mut self, note: impl Into<String>) -> usize {
        let note = note.into();
        let mut folded = 0;
        for message in &mut self.messages {
            if message.note.is_some() {
                continue;
            }
            let has_tool = message
                .pieces
                .iter()
                .any(|piece| matches!(piece, Piece::Call { .. } | Piece::Result { .. }));
            if has_tool {
                message.pieces.clear();
                message.note = Some(note.clone());
                folded += 1;
            }
        }
        folded
    }

    /// The messages a request carries: the newest few, in the shape the API wants.
    pub fn contents(&self) -> Value {
        let start = self.messages.len().saturating_sub(SENT_MESSAGES);
        let contents: Vec<Value> = self.messages[start..]
            .iter()
            .filter_map(|message| {
                let mut parts: Vec<Value> = Vec::new();
                if let Some(note) = &message.note {
                    parts.push(json!({ "text": note }));
                }
                for piece in &message.pieces {
                    match piece {
                        Piece::Text { text } => parts.push(json!({ "text": text })),
                        Piece::Call { name, args } => parts.push(json!({
                            "functionCall": { "name": name, "args": args }
                        })),
                        Piece::Result { name, answer } => parts.push(json!({
                            "functionResponse": { "name": name, "response": { "result": answer } }
                        })),
                    }
                }
                if parts.is_empty() {
                    return None;
                }
                Some(json!({
                    "role": if message.from_user { "user" } else { "model" },
                    "parts": parts,
                }))
            })
            .collect();
        Value::Array(contents)
    }

    /// What is written when the user chose to keep the chat: the newest messages, inside the size
    /// the spec gives (50 messages, 256 KB).
    pub fn save(&self) -> String {
        let mut kept = self.clone();
        if kept.messages.len() > KEPT_MESSAGES {
            kept.messages.drain(..kept.messages.len() - KEPT_MESSAGES);
        }
        loop {
            let text = serde_json::to_string(&kept).unwrap_or_else(|_| "{\"messages\":[]}".into());
            if text.len() <= KEPT_BYTES || kept.messages.is_empty() {
                return text;
            }
            kept.messages.remove(0);
        }
    }

    /// Reads a saved chat back; a file that can't be read is an empty chat, not an error.
    pub fn load(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::gemini::Call;

    fn a_chat() -> Conversation {
        let mut chat = Conversation::new();
        chat.push_user("رتّبلي فولدر Downloads");
        chat.push_model(&Turn {
            text: String::new(),
            calls: vec![Call {
                name: "propose_changes".into(),
                args: json!({ "actions": [] }),
            }],
            finish: None,
        });
        chat.push_result("propose_changes", json!({ "proposed": 18 }));
        chat
    }

    #[test]
    fn a_request_carries_the_newest_messages_in_the_apis_shape() {
        let chat = a_chat();
        let contents = chat.contents();
        let array = contents.as_array().expect("an array");
        assert_eq!(array[0]["role"], "user");
        assert_eq!(array[1]["role"], "model");
        assert!(array[1]["parts"][0].get("functionCall").is_some());
        assert!(array[2]["parts"][0].get("functionResponse").is_some());
    }

    #[test]
    fn pruning_replaces_the_big_json_with_one_line() {
        let mut chat = a_chat();
        assert_eq!(chat.prune("[Proposed 18 actions in Downloads]"), 2);
        let contents = chat.contents().to_string();
        assert!(!contents.contains("functionCall"));
        assert!(contents.contains("[Proposed 18 actions in Downloads]"));
    }

    #[test]
    fn a_long_chat_sends_only_the_newest_messages() {
        let mut chat = Conversation::new();
        for turn in 0..30 {
            chat.push_user(format!("message {turn}"));
        }
        let contents = chat.contents();
        assert_eq!(contents.as_array().unwrap().len(), SENT_MESSAGES);
        assert!(contents.to_string().contains("message 29"));
        assert!(!contents.to_string().contains("message 19"));
    }

    #[test]
    fn a_saved_chat_stays_inside_its_size() {
        let mut chat = Conversation::new();
        for turn in 0..400 {
            chat.push_user(format!("{turn} {}", "x".repeat(2000)));
        }
        let saved = chat.save();
        assert!(saved.len() <= KEPT_BYTES, "{} bytes", saved.len());
        let back = Conversation::load(&saved);
        assert!(back.messages.len() <= KEPT_MESSAGES);
        assert_eq!(back.messages.last().unwrap().pieces.len(), 1);
    }

    #[test]
    fn a_broken_file_is_an_empty_chat() {
        assert!(Conversation::load("not json").is_empty());
    }
}
