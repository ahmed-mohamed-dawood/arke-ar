// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The two calls the crate makes to Google: which models there are, and one turn of a
//! conversation.
//!
//! The key travels in the `x-goog-api-key` header and nowhere else — not in the URL, not in a
//! body, not in an error. Every failure is classified, because the spec's fallback depends on it:
//! a 404 means this model is not there for this key, a `429` means the quota is spent, and a 400
//! that mentions the tools means the model won't take them — all three move to the next model in
//! the chain instead of bothering the user.

use std::fmt;
use std::time::Duration;

use serde_json::{Value, json};

use crate::API_ROOT;
use crate::http::{Transport, TransportError};
use crate::models::{ModelInfo, parse_models};
use crate::rate_limit::retry_after;
use crate::secret::ApiKey;
use crate::settings::Lang;
use crate::tools::{ToolName, declarations};

/// What the model said in one turn: text, tool calls, or both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The model's words for this turn.
    pub text: String,
    /// The calls it wants made, in its order.
    pub calls: Vec<Call>,
    /// `STOP`, `MAX_TOKENS`, ... as the API names it.
    pub finish: Option<String>,
}

/// One function call the model asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The tool the model wants called.
    pub name: String,
    /// The arguments it gave, as it wrote them.
    pub args: Value,
}

impl Turn {
    /// Whether there is anything to show the user.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.calls.is_empty()
    }
}

/// What went wrong, in the terms the caller acts on.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The model isn't there for this key: step down the chain.
    NotFound,
    /// Another message is still being answered: single-flight means this one waits its turn.
    Busy,
    /// The quota is spent: step down, or wait what the server asked for.
    Quota {
        /// How long to wait, when Google says.
        wait: Option<Duration>,
        /// The day's allowance rather than the minute's. The two read completely differently to
        /// the user: one is a pause, the other is "come back tomorrow".
        daily: bool,
    },
    /// The model refused the tools: step down to one that takes them.
    ToolsRejected,
    /// The key is wrong or has no access: nothing to step down to.
    Auth,
    /// The network or the transport failed.
    Transport(String),
    /// The wait ran out before the answer came: the connection itself is fine.
    Slow(String),
    /// Something answered and refused us: a proxy, a captive portal.
    Refused(String),
    /// The request could not be made at all, and the network is not to blame.
    Broken(String),
    /// The user stopped the message.
    Cancelled,
    /// Anything else the API said.
    Other {
        /// The status Google answered with.
        status: u16,
        /// Google's own message.
        message: String,
    },
    /// A reply that isn't shaped like one.
    Shape(String),
}

impl ApiError {
    /// Whether another model in the chain is worth trying.
    pub fn worth_another_model(&self) -> bool {
        // A 5xx is Google's own model being overloaded, and a different model is exactly the
        // thing that answers when one is: it steps on like a spent quota does, after the retry
        // ladder for this model has run.
        matches!(
            self,
            Self::NotFound | Self::Quota { .. } | Self::ToolsRejected
        ) || matches!(self, Self::Other { status, .. } if *status >= 500)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("this model isn't available to this key"),
            Self::Busy => f.write_str("another message is still being answered"),
            Self::Quota { daily: true, .. } => f.write_str(
                "the free daily allowance is used up; it comes back after midnight Pacific",
            ),
            Self::Quota {
                wait: Some(wait), ..
            } => {
                write!(
                    f,
                    "the free quota is used up; try again in {}s",
                    wait.as_secs()
                )
            }
            Self::Quota { wait: None, .. } => f.write_str("the free quota is used up"),
            Self::ToolsRejected => f.write_str("this model won't take the tools"),
            Self::Auth => f.write_str("the key was refused: check it in Settings › Smart Assist"),
            Self::Transport(message) => write!(f, "no answer from Google ({message})"),
            Self::Slow(message) => write!(f, "the answer took longer than the wait ({message})"),
            Self::Refused(message) => write!(f, "the connection was refused ({message})"),
            Self::Broken(message) => write!(f, "the request could not be made ({message})"),
            Self::Cancelled => f.write_str("the message was stopped"),
            Self::Other { status, message } => write!(f, "Google said {status}: {message}"),
            Self::Shape(message) => write!(f, "the reply wasn't one: {message}"),
        }
    }
}

impl ApiError {
    /// Whether trying the same model again in a moment could work: Google is busy, the network
    /// blinked, or the request timed out. A refused key, a missing model or a reply that made no
    /// sense would answer the same way however many times it is asked.
    /// What a failed transport means for the user: no answer at all, an answer that refused us,
    /// a wait that ran out, or a request that could not be built. Each is a different thing to
    /// do about it, so each gets its own sentence.
    pub fn from_transport(err: TransportError) -> Self {
        match err.kind {
            crate::http::TransportKind::Network => Self::Transport(err.message),
            crate::http::TransportKind::Refused => Self::Refused(err.message),
            crate::http::TransportKind::Slow => Self::Slow(err.message),
            crate::http::TransportKind::Local => Self::Broken(err.message),
        }
    }

    pub fn retryable(&self) -> bool {
        match self {
            // A spent window is not a momentary stumble: retrying it a second later spends one
            // more request of a budget that is already gone. The turn waits it out instead.
            Self::Transport(_) => true,
            Self::Other { status, .. } => *status >= 500,
            _ => false,
        }
    }

    /// The sentence the user reads, in the language the app is showing. [`fmt::Display`] stays the
    /// developer's English: logs and tests want that one.
    pub fn text(&self, lang: Lang) -> String {
        if lang == Lang::En {
            return self.to_string();
        }
        // One short sentence each, and never the raw text Google sent: the panel shows this as
        // it is, and an English sentence inside an Arabic window reads as a crash.
        match self {
            // The day's allowance and the minute's read completely differently: one is a pause,
            // the other is "come back tomorrow". Neither is a raw number of seconds.
            Self::Quota { daily: true, .. } => {
                "وصلت حد الاستخدام اليومي. بيرجع بعد نص الليل بتوقيت المحيط الهادي.".to_owned()
            }
            Self::Quota {
                wait: Some(wait), ..
            } => {
                format!(
                    "كوتة جوجل المجانية خلصت. جرّب تاني بعد {}.",
                    said_wait(*wait)
                )
            }
            Self::Quota { wait: None, .. } => {
                "كوتة جوجل المجانية خلصت للموديل ده. جرّب بعد شوية أو استخدم مفتاح تاني.".to_owned()
            }
            Self::Other { .. } => {
                "جوجل مشغول دلوقتي وكل الموديلات اللي جرّبناها ما ردّتش. جرّب تاني بعد لحظة.".to_owned()
            }
            Self::Transport(_) => "مش قادر أوصل لجوجل، اتأكد من النت وجرّب تاني.".to_owned(),
            Self::Slow(_) => "الرد ماوصلش في الوقت المسموح. جرّب تاني.".to_owned(),
            Self::Refused(_) => {
                "حاجة في الشبكة رفضت الاتصال بجوجل. لو بتستخدم VPN أو بروكسي، جرّب من غيرهم."
                    .to_owned()
            }
            Self::Broken(_) => "المساعد مش قادر يجهّز الطلب ده.".to_owned(),
            Self::Cancelled => "وقفت الرسالة.".to_owned(),
            Self::Auth => "إعدادات جوجل محتاجة مراجعة.".to_owned(),
            Self::Busy => "في رسالة تانية لسه بتترد.".to_owned(),
            // The chain steps past a model that isn't there or won't take the tools, so these
            // only surface when nothing was left to try.
            // Each of these is a different fault, and one sentence for all three leaves the user
            // with nothing to do about any of them.
            Self::NotFound => "الموديل اللي بنكلّم بيه مش موجود عند جوجل. هنجرب غيره.".to_owned(),
            Self::ToolsRejected => {
                "جوجل رفض الأدوات اللي بنبعت بيها، فمش قادر أنفّذ الطلب ده.".to_owned()
            }
            Self::Shape(_) => "رد جوجل جه بشكل مش مفهوم، فمش قادر أكمّل.".to_owned(),
        }
    }
}

impl std::error::Error for ApiError {}

/// A wait as the user reads it: seconds under a minute, minutes above it.
fn said_wait(wait: Duration) -> String {
    let seconds = wait.as_secs();
    if seconds >= 60 {
        format!("{} دقيقة", seconds.div_ceil(60))
    } else {
        format!("{seconds} ثانية")
    }
}

/// The header the key travels in.
fn key_header(key: &ApiKey) -> Vec<(&'static str, &str)> {
    vec![("x-goog-api-key", key.expose())]
}

/// The names to try when the model list itself could not be fetched. `gemini-flash-latest` is
/// Google's own alias for whatever flash model is current, and the pinned names after it are ones
/// the API has kept. A name this key doesn't have answers "not found", and the chain passes over
/// it like any other, so a wrong guess costs one call and not the turn.
pub fn fallback_chain() -> Vec<String> {
    [
        "gemini-flash-latest",
        "gemini-2.5-flash",
        "gemini-2.0-flash",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// `GET /v1beta/models`: what this key can see.
pub fn list_models(transport: &dyn Transport, key: &ApiKey) -> Result<Vec<ModelInfo>, ApiError> {
    let url = format!("{API_ROOT}/models?pageSize=1000");
    let reply = transport
        .get(&url, &key_header(key))
        .map_err(ApiError::from_transport)?;
    if !reply.is_success() {
        return Err(classify(
            reply.status,
            &reply.body,
            reply.retry_after.as_deref(),
        ));
    }
    let models = parse_models(&reply.body).map_err(|err| ApiError::Shape(err.to_string()))?;
    if models.is_empty() {
        // A 200 with an empty list is not a working connection, and "no model" alone would hide
        // what actually came back.
        return Err(ApiError::Shape(format!(
            "Google answered 200 with no models in it; the reply began: {}",
            reply.body.chars().take(200).collect::<String>()
        )));
    }
    Ok(models)
}

/// One turn: the contents so far, the system prompt and the mode's tools.
pub fn generate(
    transport: &dyn Transport,
    key: &ApiKey,
    model: &str,
    request: &Value,
) -> Result<Turn, ApiError> {
    let url = format!("{API_ROOT}/models/{model}:generateContent");
    let body = request.to_string();
    let reply = transport
        .post_json(&url, &key_header(key), &body)
        .map_err(ApiError::from_transport)?;
    if !reply.is_success() {
        return Err(classify(
            reply.status,
            &reply.body,
            reply.retry_after.as_deref(),
        ));
    }
    parse_turn(&reply.body)
}

/// The body of a turn: system prompt, contents, the mode's tools, and the generation settings
/// that keep the answer quick (no long thinking, no rambling).
pub fn build_request(system: &str, tools: &[ToolName], contents: Value) -> Value {
    let mut request = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": contents,
        "generationConfig": {
            "temperature": 0.2,
            "candidateCount": 1,
            // The spec's "turn the over-thinking off": what the panel wants is an answer, not a
            // minute of reasoning that spends the minute's tokens.
            "thinkingConfig": { "thinkingBudget": 0 }
        },
        "safetySettings": []
    });
    // Chat Only sends no `tools` key at all, rather than an empty list.
    if !tools.is_empty() {
        request["tools"] = declarations(tools);
    }
    request
}

/// Reads a turn out of a reply body.
pub fn parse_turn(body: &str) -> Result<Turn, ApiError> {
    let value: Value = serde_json::from_str(body).map_err(|err| {
        log::warn!("gemini: reply that is not json: {} ({err})", head(body));
        ApiError::Shape(err.to_string())
    })?;
    let mut turn = Turn::default();
    if !absorb(&mut turn, &value, true)? {
        log::warn!("gemini: reply with no candidate: {}", head(body));
        return Err(ApiError::Shape("no candidate in the reply".to_owned()));
    }
    Ok(turn)
}

/// One turn, streamed: `:streamGenerateContent?alt=sse` hands the answer over as it is written,
/// so the connection is never silent for long enough to be read as a dead line. `on_text` gets
/// each piece as it arrives; the [`Turn`] that comes back is the whole answer either way.
pub fn generate_stream(
    transport: &dyn Transport,
    key: &ApiKey,
    model: &str,
    request: &Value,
    on_text: &mut dyn FnMut(&str),
) -> Result<Turn, ApiError> {
    let url = format!("{API_ROOT}/models/{model}:streamGenerateContent?alt=sse");
    let body = request.to_string();
    let reply = transport
        .post_json_stream(&url, &key_header(key), &body, on_text)
        .map_err(ApiError::from_transport)?;
    if !reply.is_success() {
        return Err(classify(
            reply.status,
            &reply.body,
            reply.retry_after.as_deref(),
        ));
    }
    parse_stream(&reply.body)
}

/// The pieces of a streamed reply, in order. The pieces are fragments of one answer, so they are
/// joined as they come and not with a newline between them. A reply that arrived as one JSON
/// object, because the server ignored `alt=sse`, is read as one.
pub fn parse_stream(body: &str) -> Result<Turn, ApiError> {
    let mut turn = Turn::default();
    let mut events = 0usize;
    let mut answered = false;
    for line in body.lines() {
        let Some(data) = line.trim().strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        events += 1;
        answered |= absorb(&mut turn, &value, false)?;
    }
    if events == 0 {
        return parse_turn(body);
    }
    if !answered {
        return Err(ApiError::Shape("the stream carried no answer".to_owned()));
    }
    Ok(turn)
}

/// Adds one reply object to `turn`: its text, its calls and its finish reason. `false` when the
/// object carries no candidate (a stream sends one such piece for the prompt and one for the
/// usage).
fn absorb(turn: &mut Turn, value: &Value, join_with_newline: bool) -> Result<bool, ApiError> {
    let Some(candidate) = value
        .get("candidates")
        .and_then(|candidates| candidates.get(0))
    else {
        return Ok(false);
    };
    if let Some(reason) = candidate
        .get("finishReason")
        .and_then(|reason| reason.as_str())
    {
        turn.finish = Some(reason.to_owned());
    }
    let parts = candidate
        .get("content")
        .and_then(|content| content.get("parts"))
        .and_then(|parts| parts.as_array())
        .cloned()
        .unwrap_or_default();
    for part in parts {
        if let Some(text) = part.get("text").and_then(|text| text.as_str()) {
            if join_with_newline && !turn.text.is_empty() {
                turn.text.push('\n');
            }
            turn.text.push_str(text);
        }
        if let Some(call) = part.get("functionCall") {
            let name = call
                .get("name")
                .and_then(|name| name.as_str())
                .ok_or_else(|| ApiError::Shape("a call with no name".to_owned()))?;
            turn.calls.push(Call {
                name: name.to_owned(),
                args: call.get("args").cloned().unwrap_or_else(|| json!({})),
            });
        }
    }
    Ok(true)
}

/// Turns a failed reply into the error the caller acts on. Only the API's own message is kept:
/// nothing from the request goes into it.
/// The first part of a body, for a log line: enough to tell a rejected tool schema from a wrong
/// model name, and short enough not to fill the file.
fn head(body: &str) -> String {
    body.chars().take(300).collect()
}

pub fn classify(status: u16, body: &str, header: Option<&str>) -> ApiError {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(|message| message.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(300).collect());
    let lower = message.to_lowercase();
    // Every failure says what came back, once, in the log: without it the three faults below are
    // one sentence and nobody can tell them apart afterwards.
    log::warn!("gemini: status {status}, body {}", head(body));
    match status {
        404 => ApiError::NotFound,
        // A 429 always names a window, even when Google's own words don't: the free tier's
        // limit is per minute, so a minute is the wait when nothing else is said.
        429 => ApiError::Quota {
            wait: Some(retry_after(header, body).unwrap_or(Duration::from_secs(60))),
            daily: crate::rate_limit::is_daily(body, retry_after(header, body)),
        },
        400 | 422 if mentions_tools(&lower) => ApiError::ToolsRejected,
        401 | 403 => ApiError::Auth,
        other => ApiError::Other {
            status: other,
            message,
        },
    }
}

fn mentions_tools(lower: &str) -> bool {
    lower.contains("function") || lower.contains("tool") || lower.contains("declaration")
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;

    /// Arabic when the app is Arabic: the panel shows these sentences, not `Display`.
    fn has_arabic(text: &str) -> bool {
        text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
    }

    #[test]
    fn a_refusal_is_worded_in_the_language_the_app_shows() {
        let english = ApiError::Auth.text(Lang::En);
        let arabic = ApiError::Auth.text(Lang::Ar);
        assert_eq!(english, ApiError::Auth.to_string());
        assert_ne!(english, arabic);
        assert!(has_arabic(&arabic), "{arabic}");
        assert!(!has_arabic(&english), "{english}");
    }

    #[test]
    fn a_text_reply_is_a_turn_with_text() {
        let body =
            r#"{"candidates":[{"content":{"parts":[{"text":"مرحبا"}]},"finishReason":"STOP"}]}"#;
        let turn = parse_turn(body).expect("a turn");
        assert_eq!(turn.text, "مرحبا");
        assert!(turn.calls.is_empty());
        assert_eq!(turn.finish.as_deref(), Some("STOP"));
    }

    #[test]
    fn a_call_reply_is_a_turn_with_the_call() {
        let body = r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"search_files","args":{"ext":"pdf","min_size_mb":200}}}]}}]}"#;
        let turn = parse_turn(body).expect("a turn");
        assert_eq!(turn.calls.len(), 1);
        assert_eq!(turn.calls[0].name, "search_files");
        assert_eq!(turn.calls[0].args["ext"], "pdf");
    }

    #[test]
    fn the_modes_tools_are_what_a_request_carries() {
        let contents = json!([{ "role": "user", "parts": [{ "text": "hi" }] }]);
        let none = build_request("s", &[], contents.clone());
        assert!(
            none.get("tools").is_none(),
            "Chat Only must not send a tools key"
        );
        let some = build_request("s", &[ToolName::SearchFiles], contents);
        assert_eq!(
            some["tools"][0]["functionDeclarations"][0]["name"],
            "search_files"
        );
        assert_eq!(
            some["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            0
        );
    }

    #[test]
    fn the_days_allowance_is_its_own_sentence() {
        let daily = ApiError::Quota {
            wait: Some(Duration::from_secs(66_174)),
            daily: true,
        };
        assert_eq!(
            daily.text(crate::settings::Lang::Ar),
            "وصلت حد الاستخدام اليومي. بيرجع بعد نص الليل بتوقيت المحيط الهادي."
        );
        // Not a countdown: nothing about it is a pause to sit through.
        assert!(matches!(daily, ApiError::Quota { daily: true, .. }));
    }

    #[test]
    fn a_429_is_a_quota_with_the_servers_wait() {
        let body = r#"{"error":{"code":429,"message":"Quota exceeded","details":[
            {"retryDelay":"9s"}]}}"#;
        assert_eq!(
            classify(429, body, None),
            ApiError::Quota {
                wait: Some(Duration::from_secs(9)),
                daily: false
            }
        );
        // No window named: the free tier's limit is per minute, so a minute is the wait.
        assert_eq!(
            classify(429, r#"{"error":{"message":"limit: 0"}}"#, None),
            ApiError::Quota {
                wait: Some(Duration::from_secs(60)),
                daily: false
            }
        );
    }

    #[test]
    fn a_404_and_a_refused_tool_both_move_to_the_next_model() {
        assert!(classify(404, "{}", None).worth_another_model());
        let refused = r#"{"error":{"message":"Function calling is not supported for this model"}}"#;
        assert_eq!(classify(400, refused, None), ApiError::ToolsRejected);
        assert!(
            !classify(403, r#"{"error":{"message":"API key not valid"}}"#, None)
                .worth_another_model()
        );
    }

    #[test]
    fn an_error_never_carries_the_key() {
        let key = ApiKey::new("AIzaSyD-EXAMPLE-example_example_example").unwrap();
        let body =
            r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}"#;
        let error = classify(400, body, None);
        let shown = format!("{error}");
        assert!(!shown.contains(key.expose()));
        assert!(!format!("{error:?}").contains(key.expose()));
    }

    #[test]
    fn a_reply_that_is_not_a_reply_is_a_shape_error() {
        assert!(matches!(parse_turn("{}"), Err(ApiError::Shape(_))));
        assert!(matches!(parse_turn("nonsense"), Err(ApiError::Shape(_))));
    }
}
