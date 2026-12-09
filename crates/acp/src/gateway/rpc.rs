//! The page's JSON-RPC methods as a type: `Request` (one variant per method this backend serves,
//! tagged by `method`, its params as `params`) and `RpcError` (the three codes the page reads).
//!
//! Hermes's `tui_gateway/server.py` routes by a dict of method name to handler; the page's side is
//! `apps/desktop/src/api/canonical-protocol.ts`. A name that is not a variant is -32601 ("not
//! here", ground rule 5): `Request::parse` answers it, with the old message, for any spelling
//! that is not exactly a served name (other case, spaces, empty).
//!
//! Params are **lenient on purpose**. Hermes's page sends loose JSON (a missing field, a number
//! where a string was expected, `null` params, an object with fields a method ignores) and the
//! handlers always read it as `params["field"].as_str()...`, so the old backend never answered
//! "invalid params" for the shape of the JSON itself: a field of the wrong type was the same as an
//! absent one, and what a method requires it checks itself (`SessionRef::id()` is the
//! "session_id is required" the methods answered). Each params type here is built by
//! `FromParams::from_params` from the raw value with exactly those reads, so parsing never
//! fails; serde's own struct deserializer would reject `null` and accept an array, so it is not
//! used. Methods whose handler hands the params on to a long function that reads many fields
//! (`session.create`, `prompt.submit`, `session.mutate`, ...) carry `Raw`, the value as sent.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// JSON-RPC's "method not found".
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const SERVER_ERROR: i64 = -32000;

/// A session whose turn runs refuses edits, restores and moves (the frozen policy would change
/// under it). The page reads the typed reason off the error's `data` (`canonical-protocol.ts`
/// `failure()`, the move's "busy" notice) and matches the prose otherwise (`isSessionBusyError`).
pub const BUSY: &str = "session busy";

/// Why a request failed, with the code and text the page and the ACP server read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcError {
    /// -32601: not a method this backend serves. Holds the method name as the page sent it.
    MethodNotFound(String),
    /// -32602: a required param is missing or refused.
    InvalidParams(String),
    /// -32000: it failed; the message is shown to the user.
    Server(String),
    /// -32000 `session busy`, with `data: {"reason": "session_busy"}`.
    Busy,
}

impl RpcError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidParams(message.into())
    }

    /// -32000. The busy refusal's text is the typed `Busy` whichever way it was written (the
    /// old check for the `data` was on the message).
    pub fn server(message: impl Into<String>) -> Self {
        let message = message.into();
        if message == BUSY {
            Self::Busy
        } else {
            Self::Server(message)
        }
    }

    /// A failure from `anyhow`, with its whole chain (`{e:#}`), as the handlers always wrote it.
    pub fn failed(error: impl std::fmt::Display) -> Self {
        Self::server(format!("{error:#}"))
    }

    pub fn code(&self) -> i64 {
        match self {
            Self::MethodNotFound(_) => METHOD_NOT_FOUND,
            Self::InvalidParams(_) => INVALID_PARAMS,
            Self::Server(_) | Self::Busy => SERVER_ERROR,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::MethodNotFound(method) => format!("Method not found: {method}"),
            Self::InvalidParams(message) | Self::Server(message) => message.clone(),
            Self::Busy => BUSY.to_string(),
        }
    }

    /// The error object's `data`: the typed reason of a busy session, nothing else has one.
    pub fn data(&self) -> Option<Value> {
        matches!(self, Self::Busy).then(|| json!({"reason": "session_busy"}))
    }

    /// The error as the JSON-RPC `error` member.
    pub fn to_json(&self) -> Value {
        let mut error = json!({"code": self.code(), "message": self.message()});
        if let Some(data) = self.data() {
            error["data"] = data;
        }
        error
    }

    /// `(code, message)`, the shape `Gateway::call` gives the ACP server.
    pub fn into_parts(self) -> (i64, String) {
        (self.code(), self.message())
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for RpcError {}

/// What a handler returns.
pub type Reply = Result<Value, RpcError>;

/// A method's params, read the way the handlers always read them (see the module doc).
pub trait FromParams {
    fn from_params(params: &Value) -> Self;
}

/// Deserializes through the raw value, so every shape of `params` (absent, `null`, an array, a
/// number) gives a value instead of an error.
#[derive(Debug, Clone, PartialEq)]
pub struct P<T>(pub T);

impl<'de, T: FromParams> Deserialize<'de> for P<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(P(T::from_params(&value)))
    }
}

/// A method that takes no params: whatever came with it is ignored.
#[derive(Debug, Clone, PartialEq)]
pub struct Nothing;

impl FromParams for Nothing {
    fn from_params(_: &Value) -> Self {
        Nothing
    }
}

/// The params as the page sent them, for the handlers that read many fields themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct Raw(pub Value);

impl FromParams for Raw {
    fn from_params(params: &Value) -> Self {
        Raw(params.clone())
    }
}

fn string(params: &Value, field: &str) -> Option<String> {
    params[field].as_str().map(str::to_string)
}

fn text(params: &Value, field: &str) -> String {
    string(params, field).unwrap_or_default()
}

/// `{session_id}`: which session. `id()` is `session_id(params)?`: a missing or non-string id is
/// -32602 "session_id is required".
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRef {
    pub session_id: Option<String>,
}

impl SessionRef {
    pub fn id(&self) -> Result<String, RpcError> {
        self.session_id
            .clone()
            .ok_or_else(|| RpcError::invalid("session_id is required"))
    }
}

impl FromParams for SessionRef {
    fn from_params(params: &Value) -> Self {
        Self {
            session_id: string(params, "session_id"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelOptions {
    pub session_id: Option<String>,
}

impl FromParams for ModelOptions {
    fn from_params(params: &Value) -> Self {
        Self {
            session_id: string(params, "session_id"),
        }
    }
}

/// `config.set`: `key` "model" is the model picker (it reads the whole params); any other key is
/// a Settings value, or a session's reasoning effort.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSet {
    pub raw: Value,
    /// `key` is exactly the string "model".
    pub model: bool,
    pub key: String,
    pub value: Value,
    pub session_id: Option<String>,
}

impl FromParams for ConfigSet {
    fn from_params(params: &Value) -> Self {
        Self {
            raw: params.clone(),
            model: params["key"] == "model",
            key: text(params, "key"),
            value: params["value"].clone(),
            session_id: string(params, "session_id"),
        }
    }
}

/// `slash.exec`: the command line, and the params for the commands that read the session.
#[derive(Debug, Clone, PartialEq)]
pub struct SlashExec {
    pub raw: Value,
    pub command: Option<String>,
}

impl FromParams for SlashExec {
    fn from_params(params: &Value) -> Self {
        Self {
            raw: params.clone(),
            command: string(params, "command"),
        }
    }
}

/// `image.attach`: the path, trimmed (and the params, for `image.attach_bytes`'s upload).
#[derive(Debug, Clone, PartialEq)]
pub struct ImageAttach {
    pub raw: Value,
    pub session: SessionRef,
    pub path: String,
}

impl FromParams for ImageAttach {
    fn from_params(params: &Value) -> Self {
        Self {
            raw: params.clone(),
            session: SessionRef::from_params(params),
            path: text(params, "path").trim().to_string(),
        }
    }
}

/// `approval.respond` / `clarify.respond`: the prompt's id (`prompt_id`, else `request_id`) and
/// both answer fields (the method reads `choice` or `answer`).
#[derive(Debug, Clone, PartialEq)]
pub struct Respond {
    pub prompt_id: Option<String>,
    pub choice: String,
    pub answer: String,
}

impl FromParams for Respond {
    fn from_params(params: &Value) -> Self {
        Self {
            prompt_id: params["prompt_id"]
                .as_str()
                .or(params["request_id"].as_str())
                .map(str::to_string),
            choice: text(params, "choice"),
            answer: text(params, "answer"),
        }
    }
}

/// Every method this backend serves. The variant's name is the method with dots as capitals;
/// `Request::parse` is the only way in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Request {
    #[serde(rename = "model.options")]
    ModelOptions(P<ModelOptions>),
    #[serde(rename = "config.set")]
    ConfigSet(P<ConfigSet>),
    #[serde(rename = "commands.catalog")]
    CommandsCatalog(P<Nothing>),
    #[serde(rename = "slash.exec")]
    SlashExec(P<SlashExec>),
    #[serde(rename = "session.rewind")]
    SessionRewind(P<Raw>),
    #[serde(rename = "image.attach_bytes")]
    ImageAttachBytes(P<ImageAttach>),
    #[serde(rename = "session.delete")]
    SessionDelete(P<SessionRef>),
    #[serde(rename = "session.create")]
    SessionCreate(P<Raw>),
    #[serde(rename = "session.resume")]
    SessionResume(P<Raw>),
    #[serde(rename = "prompt.submit")]
    PromptSubmit(P<Raw>),
    #[serde(rename = "approval.respond")]
    ApprovalRespond(P<Respond>),
    #[serde(rename = "clarify.respond")]
    ClarifyRespond(P<Respond>),
    #[serde(rename = "session.interrupt")]
    SessionInterrupt(P<SessionRef>),
}

impl Request {
    /// The request for `method` with `params` (`Null` when the frame had none). A name that is
    /// not exactly a served method is `MethodNotFound`; params never make a served method fail
    /// here (see the module doc).
    pub fn parse(method: &str, params: &Value) -> Result<Self, RpcError> {
        // `from_value` wants an owned value: one clone of the params, which the handlers clone
        // anyway.
        serde_json::from_value(json!({"method": method, "params": params}))
            .map_err(|_| RpcError::MethodNotFound(method.to_string()))
    }
}

/// Every name `Request` serves (the methods the ACP server calls), one per variant.
#[cfg(test)]
pub const SERVED: &[&str] = &[
    "model.options",
    "config.set",
    "commands.catalog",
    "slash.exec",
    "session.rewind",
    "image.attach_bytes",
    "session.delete",
    "session.create",
    "session.resume",
    "prompt.submit",
    "approval.respond",
    "clarify.respond",
    "session.interrupt",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(method: &str, params: Value) -> Request {
        Request::parse(method, &params).unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    #[test]
    fn the_served_list_is_the_enum() {
        // A variant added without its name here (or the reverse) fails this, so the other tests
        // really cover every method.
        let source = include_str!("rpc.rs");
        let from = source.find("pub enum Request {").unwrap();
        let to = source.find("impl Request {").unwrap();
        let text = &source[from..to];
        for method in SERVED {
            assert!(
                text.contains(&format!("rename = \"{method}\")")),
                "{method}"
            );
        }
        assert_eq!(text.matches("rename = \"").count(), SERVED.len());
    }

    #[test]
    fn every_served_method_parses_from_any_params() {
        let shapes = [
            Value::Null,
            json!({}),
            json!([]),
            json!(["a", 1]),
            json!("text"),
            json!(7),
            json!(1.5),
            json!(true),
            json!({"session_id": 5, "text": null, "folders": "x", "days": "7"}),
            json!({"session_id": "s", "payload": {"a": [1, {"b": null}]}}),
        ];
        assert_eq!(SERVED.len(), 13);
        for method in SERVED {
            for shape in &shapes {
                assert!(Request::parse(method, shape).is_ok(), "{method} {shape}");
            }
        }
    }

    #[test]
    fn a_name_that_is_not_exactly_served_is_method_not_found_with_the_old_text() {
        for name in [
            "nope.nothing",
            "Gateway.Ping",
            "GATEWAY.PING",
            "gateway.ping ",
            " gateway.ping",
            "gateway.ping\n",
            "gateway.ping\0",
            "",
            " ",
            ".",
            "gateway",
            "gateway.",
            "session.save",
            "session.list",
            "terminal.resize",
            "voice.toggle",
            "config.show",
            "event",
            "rpc.discover",
            "session.foreign",
            "prompt.submit.",
            "projects.Tree",
            "session.branch ",
            "gateway.ping/",
        ] {
            let error = Request::parse(name, &json!({"session_id": "s"})).unwrap_err();
            assert_eq!(
                error,
                RpcError::MethodNotFound(name.to_string()),
                "{name:?}"
            );
            assert_eq!(error.code(), -32601);
            assert_eq!(error.message(), format!("Method not found: {name}"));
            assert_eq!(error.data(), None);
            assert_eq!(
                error.to_json(),
                json!({"code": -32601, "message": format!("Method not found: {name}")})
            );
        }
        // The names the page probes and this backend deliberately doesn't serve.
        for name in [
            "session.save",
            "terminal.resize",
            "voice.toggle",
            "session.list",
        ] {
            assert!(!SERVED.contains(&name));
        }
    }

    #[test]
    fn errors_keep_their_codes_texts_and_data() {
        assert_eq!(
            RpcError::invalid("x").into_parts(),
            (-32602, "x".to_string())
        );
        assert_eq!(
            RpcError::server("y").into_parts(),
            (-32000, "y".to_string())
        );
        assert_eq!(
            RpcError::Busy.into_parts(),
            (-32000, "session busy".to_string())
        );
        assert_eq!(
            RpcError::Busy.to_json(),
            json!({"code": -32000, "message": "session busy", "data": {"reason": "session_busy"}})
        );
        assert_eq!(
            RpcError::server("y").to_json(),
            json!({"code": -32000, "message": "y"})
        );
        // The same text as a plain failure is the busy refusal too (the old check was on the
        // message): `rollback` and `rewind_turn` wrote it as a string.
        assert_eq!(RpcError::server("session busy"), RpcError::Busy);
        assert_eq!(RpcError::failed("a b").message(), "a b");
    }

    #[test]
    fn the_pages_payloads_land_in_the_typed_fields() {
        // Payloads the live checks (and so the page) send.
        let Request::ConfigSet(P(set)) = parse(
            "config.set",
            json!({"session_id": "s", "key": "reasoning", "value": "high"}),
        ) else {
            panic!()
        };
        assert!(!set.model);
        assert_eq!(set.key, "reasoning");
        assert_eq!(set.session_id.as_deref(), Some("s"));
        let Request::ConfigSet(P(set)) = parse(
            "config.set",
            json!({"key": "model", "value": "m --provider p"}),
        ) else {
            panic!()
        };
        assert!(set.model);
        let Request::ApprovalRespond(P(answer)) = parse(
            "approval.respond",
            json!({"session_id": "s", "prompt_id": "p1", "choice": "deny"}),
        ) else {
            panic!()
        };
        assert_eq!(answer.prompt_id.as_deref(), Some("p1"));
        assert_eq!(answer.choice, "deny");
        // `request_id` stands in for `prompt_id`.
        let Request::ClarifyRespond(P(answer)) = parse(
            "clarify.respond",
            json!({"request_id": "r1", "answer": "blue"}),
        ) else {
            panic!()
        };
        assert_eq!(
            (answer.prompt_id.as_deref(), answer.answer.as_str()),
            (Some("r1"), "blue")
        );
        let Request::PromptSubmit(P(Raw(raw))) = parse(
            "prompt.submit",
            json!({"session_id": "s", "text": "hi", "submission_id": "a"}),
        ) else {
            panic!()
        };
        assert_eq!(raw["submission_id"], "a");
    }

    #[test]
    fn a_field_of_the_wrong_type_reads_as_absent_and_numbers_do_not_become_strings() {
        // `params["x"].as_str()` was None for a number: still is.
        let Request::SessionDelete(P(session)) = parse("session.delete", json!({"session_id": 5}))
        else {
            panic!()
        };
        assert_eq!(
            session.id(),
            Err(RpcError::invalid("session_id is required"))
        );
        // An array is not read positionally, as serde's struct deserializer would.
        let Request::ApprovalRespond(P(answer)) = parse("approval.respond", json!(["p1", "deny"]))
        else {
            panic!()
        };
        assert_eq!(answer.prompt_id, None);
    }
}
