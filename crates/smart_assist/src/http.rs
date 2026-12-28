// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The one thing this crate needs from the outside world: an HTTPS request.
//!
//! Atheer already has a transport on every platform (ureq with the system's certificates on
//! Linux, WinHTTP on Windows), and adding a second one for one feature would put a TLS stack and
//! its certificates into the exe twice. So the crate asks for a [`Transport`] instead of owning
//! one: `atheer-app` hands over the platform's, and the tests hand over a stub that answers from a
//! script.

use std::fmt;

/// A reply as the crate needs it: the status, the body, and the one header the rate limiter
/// reads.
#[derive(Clone, Debug)]
pub struct Reply {
    /// The HTTP status the server answered with.
    pub status: u16,
    /// The reply's body as text.
    pub body: String,
    /// `Retry-After`, when the server sent one.
    pub retry_after: Option<String>,
}

impl Reply {
    /// A reply for the tests and for a transport that has nothing but a status and a body.
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            retry_after: None,
        }
    }

    /// Whether the status is one of the 2xx.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What a transport can fail with. The messages are the transport's own and carry no request
/// headers: a failure is shown to the user, and the key travels in a header.
#[derive(Clone, Debug)]
pub struct TransportError {
    /// What went wrong, as the system put it. Never holds the key.
    pub message: String,
    /// Which kind of failure it was: the user is told a different thing for each, because the
    /// thing to do about them is different.
    pub kind: TransportKind,
}

/// The four kinds of transport failure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransportKind {
    /// No answer at all: no network, a TLS failure, or the request timed out.
    #[default]
    Network,
    /// Something answered and refused us: a proxy's 407, a captive portal's page.
    Refused,
    /// The answer was still on its way when the wait ran out: nothing is wrong with the
    /// connection, the wait was shorter than the answer.
    Slow,
    /// Nothing to do with the network: the URL was wrong, the HTTP stack wasn't there, or the
    /// system wouldn't take the request. This one is the app's own fault.
    Local,
}

impl TransportError {
    /// A transport failure with its own sentence: a network one unless the caller says otherwise.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: TransportKind::Network,
        }
    }

    /// A transport failure of a known kind.
    pub fn of(kind: TransportKind, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind,
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TransportError {}

/// The transport the app supplies. `headers` never holds the key: [`crate::gemini::Client`] keeps
/// the key out of what it hands over by sending it in its own argument, which the implementation
/// sets on the request and never logs.
pub trait Transport: Send + Sync {
    /// `GET url`, with `headers` (name, value) pairs.
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Reply, TransportError>;

    /// `POST url` with a JSON body.
    fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Result<Reply, TransportError>;

    /// `POST url` with a JSON body, the reply handed over as it arrives. A transport that cannot
    /// stream answers with the whole reply at once, which is the same [`Reply`].
    fn post_json_stream(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
        _on_chunk: &mut dyn FnMut(&str),
    ) -> Result<Reply, TransportError> {
        self.post_json(url, headers, body)
    }
}

/// A transport that refuses everything: what a headless build or a test gets when nobody supplied
/// one. It says so plainly instead of pretending the network is down.
pub struct NoTransport;

impl Transport for NoTransport {
    fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
        Err(TransportError::new(
            "no HTTPS transport is wired into this build",
        ))
    }

    fn post_json(
        &self,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &str,
    ) -> Result<Reply, TransportError> {
        Err(TransportError::new(
            "no HTTPS transport is wired into this build",
        ))
    }
}
