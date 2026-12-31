//! Talking to Google's servers for AI programs: the Model Context Protocol, without a session, and the question Google
//! may ask the person before something is done. https://developers.google.com/workspace/guides/mcp-elicitation
use super::account::Account;
use super::{fail, read_error, visible, Fail, Problem};
use crate::gateway::http::{word, Http};
use crate::gateway::{Error, Kind};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE};
use reqwest::Method;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const VERSION: &str = "2026-07-28";
const NO: &str = "DENY_ONCE";

/// What Google wants to know from the person before it goes on. Only the person may answer it, never the model.
#[derive(Clone, PartialEq, Debug)]
pub struct Question {
    /// What Google shows about the action, in Markdown.
    pub message: String,
    pub title: String,
    /// Google's word for each choice, and what the person reads.
    pub choices: Vec<(String, String)>,
    /// Google's own note, given back as it came.
    state: String,
}

/// The person's answer. It exists only for a choice that Google offered.
pub struct Answer {
    state: String,
    choice: String,
}

impl Question {
    fn read(result: &Value) -> Option<Self> {
        let form = &result["inputRequests"]["approval_choice"]["params"];
        let ask = &form["requestedSchema"]["properties"]["approval_choice"];
        let text = |v: &Value| v.as_str().map(visible);
        let (words, names) = (ask["enum"].as_array()?, ask["enumNames"].as_array()?);
        let choices: Vec<_> = words.iter().zip(names).filter_map(|(w, n)| Some((w.as_str()?.to_string(), text(n)?))).collect();
        let complete = choices.len() == words.len() && names.len() == words.len() && choices.iter().any(|c| c.0 == NO) && choices.len() > 1;
        complete.then_some(Question { message: text(&form["message"])?, title: text(&ask["title"])?, choices, state: result["requestState"].as_str()?.into() })
    }

    pub fn answer(&self, choice: &str) -> Option<Answer> {
        self.choices.iter().any(|c| c.0 == choice).then(|| Answer { state: self.state.clone(), choice: choice.into() })
    }
}

impl Answer {
    pub(super) fn is_no(&self) -> bool {
        self.choice == NO
    }
}

pub(super) enum Reply {
    Done(Value),
    /// Nothing has been done yet.
    Asks(Question),
}

impl Account {
    /// Has Google do one thing, with a new short pass if the old one is refused. Nothing else is ever tried again here.
    pub(super) async fn tool(&self, to: &Http, name: &'static str, arguments: Value, answer: Option<&Answer>) -> Result<Reply, Fail> {
        let mut params = json!({
            "name": name,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": VERSION,
                "io.modelcontextprotocol/clientInfo": { "name": "EsyPilot", "version": env!("CARGO_PKG_VERSION") },
                "io.modelcontextprotocol/clientCapabilities": { "elicitation": { "form": {} } },
            },
        });
        params["arguments"] = arguments;
        if let Some(a) = answer {
            params["requestState"] = json!(a.state);
            params["inputResponses"] = json!({ "approval_choice": { "action": "accept", "content": { "approval_choice": a.choice } } });
        }
        let mut body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call" });
        body["params"] = params;
        let body = body.to_string().into_bytes();
        let within = self.google.patience + Duration::from_millis(body.len() as u64 / 50); // at least 50 KB a second
        let mut renewed = false;
        loop {
            let fixed = |v: &'static str| HeaderValue::from_static(v);
            let headers = HeaderMap::from_iter([
                (AUTHORIZATION, self.token().await?.0),
                (CONTENT_TYPE, fixed("application/json")),
                (ACCEPT, fixed("application/json, text/event-stream")),
                (ACCEPT_LANGUAGE, fixed("en")),
                (HeaderName::from_static("mcp-protocol-version"), fixed(VERSION)),
                (HeaderName::from_static("mcp-method"), fixed("tools/call")),
                (HeaderName::from_static("mcp-name"), fixed(name)),
            ]);
            let start = Instant::now();
            match to.call(Method::POST, "/mcp/v1", headers, body.clone(), within, read_error).await.and_then(read) {
                Ok(r) => {
                    let asks = if matches!(r, Reply::Asks(_)) { ", asks the person first" } else { "" };
                    info!("gmail, {name}: {} ms, {} bytes sent{asks}", start.elapsed().as_millis(), body.len());
                    return Ok(r);
                }
                Err(e) if e.said.as_ref().is_some_and(|s| s.0 == 401) => {
                    self.stale();
                    if std::mem::replace(&mut renewed, true) {
                        // Google has just given this pass and its server does not take it: the registration is not for
                        // AI programs.
                        fail(name, e);
                        return Err(Fail { problem: Problem::NotAgent, refused: true });
                    }
                }
                Err(e) => return Err(fail(name, e)),
            }
        }
    }
}

fn told(status: u16, reason: &str) -> Error {
    let mut e = Error::new(Kind::Unexpected, format!("answered with {status} {reason}"));
    e.said = Some((status, reason.into()));
    e
}

/// A refusal may also come with the status 200; then Google's own number for it stands inside.
pub(super) fn read(v: Value) -> Result<Reply, Error> {
    let result = &v["result"];
    let kind = result["resultType"].as_str();
    if !v["error"].is_null() || result["isError"] == true {
        let (_, reason) = read_error(&v);
        let status = match v["error"]["code"].as_i64() {
            Some(-32603) => 500,
            Some(_) => 400, // the call itself was not understood
            None => result["_meta"]["google.com/error"]["code"].as_u64().and_then(|c| u16::try_from(c).ok()).unwrap_or(0),
        };
        return Err(told(status, &word(&reason)));
    }
    if kind == Some("input_required") {
        // Google waits, so nothing has been done, whether the question can be read or not.
        return Question::read(result).map(Reply::Asks).ok_or_else(|| told(400, "a question EsyPilot cannot read"));
    }
    let done = result["structuredContent"].is_object() && kind.is_none_or(|k| k == "complete");
    done.then(|| Reply::Done(result["structuredContent"].clone())).ok_or_else(|| Error::new(Kind::Unexpected, "no result in the answer"))
}
