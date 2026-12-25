//! Anthropic's Messages API (platform.claude.com/docs, read 25 December 2026).
use super::http::{secret_header, word, Http};
use super::keys::Secret;
use super::{Conversation, Error, Event, Kind, Model, Reply, ToolCall, Turn, Usage};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{json, Value};

/// Fixed, so that changes on their side reach us only when we choose to move.
const VERSION: &str = "2026-10-21";

fn headers(key: &Secret) -> Result<HeaderMap, Error> {
    let mut h = HeaderMap::new();
    h.insert("x-api-key", secret_header(key.expose())?);
    h.insert("anthropic-version", HeaderValue::from_static(VERSION));
    Ok(h)
}

/// `{"error": {"type": …, "details": {"error_code": …}}}`. Their wording may change, so it is never matched, and it is
/// never logged because it can quote the request.
fn read_error(v: &Value) -> (Option<Kind>, String) {
    let e = &v["error"];
    let kind = e["type"].as_str().unwrap_or("");
    let code = e["details"]["error_code"].as_str().unwrap_or("");
    let k = if code.ends_with("spend_limit_reached") {
        Some(Kind::NoCredit)
    } else {
        match kind {
            "authentication_error" => Some(Kind::Key),
            "billing_error" => Some(Kind::NoCredit),
            "permission_error" | "not_found_error" => Some(Kind::ModelUnavailable),
            "request_too_large" => Some(Kind::TooLong),
            "rate_limit_error" | "overloaded_error" | "api_error" | "timeout_error" => Some(Kind::Busy),
            _ => None,
        }
    };
    (k, format!("{kind} {code}"))
}

pub async fn models(http: &Http, key: &Secret) -> Result<Vec<Model>, Error> {
    let v = http.get("/v1/models?limit=1000", headers(key)?, read_error).await?;
    let list = v["data"].as_array().ok_or_else(|| Error::new(Kind::Unexpected, "no model list"))?;
    Ok(list
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_string();
            Some(Model {
                name: m["display_name"].as_str().unwrap_or(&id).to_string(),
                id,
                context: m["max_input_tokens"].as_u64(),
                max_output: m["max_tokens"].as_u64(),
            })
        })
        .collect())
}

pub async fn send(http: &Http, key: &Secret, c: &Conversation, max_output: u32, on: &mut impl FnMut(Event), used: &mut Option<Usage>) -> Result<Reply, Error> {
    let mut events = http.stream("/v1/messages", headers(key)?, &body(c, max_output), read_error).await?;
    let mut a = Assembly::default();
    while let Some(data) = events.next().await? {
        let ended = a.feed(&data, on);
        *used = Some(a.usage);
        if ended? {
            // The rest of the connection is empty; reading to its end lets the next turn reuse it.
            let _ = tokio::time::timeout(std::time::Duration::from_millis(200), events.next()).await;
            return a.finish();
        }
    }
    Err(Error::new(Kind::Network, "reply ended early"))
}

fn body(c: &Conversation, max_output: u32) -> Value {
    let cache = json!({"type": "ephemeral"});
    let messages: Vec<Value> = c
        .turns
        .iter()
        .map(|t| match t {
            Turn::Person(text) => json!({"role": "user", "content": [{"type": "text", "text": text}]}),
            Turn::Model(blocks) => json!({"role": "assistant", "content": blocks}),
            Turn::Results(results) => json!({"role": "user", "content": results.iter().map(|r| json!({
                "type": "tool_result", "tool_use_id": r.call_id, "content": r.content, "is_error": r.is_error,
            })).collect::<Vec<_>>()}),
        })
        .collect();
    // The top-level marker caches the conversation so far, the one on the instructions the part every task shares.
    let mut b = json!({"model": c.model, "max_tokens": max_output, "stream": true, "cache_control": cache, "messages": messages});
    if !c.system.is_empty() {
        b["system"] = json!([{"type": "text", "text": c.system, "cache_control": cache}]);
    }
    if !c.tools.is_empty() {
        b["tools"] = c.tools.iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema})).collect();
    }
    b
}

/// Puts a reply together from its events.
#[derive(Default)]
struct Assembly {
    blocks: Vec<Value>,
    /// Per block: the tool arguments so far, and whether the block has ended.
    json: Vec<(String, bool)>,
    stop: String,
    usage: Usage,
}

impl Assembly {
    /// Returns true when the reply is complete.
    fn feed(&mut self, data: &str, on: &mut impl FnMut(Event)) -> Result<bool, Error> {
        let bad = |what: &str| Error::new(Kind::Unexpected, what);
        let v: Value = serde_json::from_str(data).map_err(|_| bad("event is not JSON"))?;
        let at = v["index"].as_u64().unwrap_or(u64::MAX) as usize;
        match v["type"].as_str().unwrap_or("") {
            "message_start" => self.count(&v["message"]["usage"]),
            "content_block_start" => {
                if at != self.blocks.len() {
                    return Err(bad("blocks out of order"));
                }
                if let Some(t) = v["content_block"]["text"].as_str().filter(|t| !t.is_empty()) {
                    on(Event::Text(t.into()));
                }
                self.blocks.push(v["content_block"].clone());
                self.json.push(Default::default());
            }
            "content_block_delta" => {
                let block = self.blocks.get_mut(at).ok_or_else(|| bad("piece of an unknown block"))?;
                let d = &v["delta"];
                let mut add = |field: &str| {
                    let piece = d[field].as_str().unwrap_or("");
                    block[field] = format!("{}{piece}", block[field].as_str().unwrap_or("")).into();
                };
                match d["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        add("text");
                        on(Event::Text(d["text"].as_str().unwrap_or("").into()));
                    }
                    "thinking_delta" => add("thinking"),
                    "signature_delta" => block["signature"] = d["signature"].clone(),
                    "input_json_delta" => self.json[at].0.push_str(d["partial_json"].as_str().unwrap_or("")),
                    _ => {}
                }
            }
            "content_block_stop" => self.json.get_mut(at).ok_or_else(|| bad("end of an unknown block"))?.1 = true,
            "message_delta" => {
                if let Some(s) = v["delta"]["stop_reason"].as_str() {
                    self.stop = s.into();
                }
                self.count(&v["usage"]);
            }
            "message_stop" => return Ok(true),
            "error" => {
                let (kind, words) = read_error(&v);
                return Err(Error::new(kind.unwrap_or(Kind::Unexpected), format!("in the reply: {}", word(&words))));
            }
            _ => {} // ping, and event types newer than this code
        }
        Ok(false)
    }

    /// Counts are running totals, and a later event may leave some out. Their `input_tokens` leaves the cached part out.
    fn count(&mut self, u: &Value) {
        let was = self.usage.input - self.usage.cache_read - self.usage.cache_write;
        let fresh = u["input_tokens"].as_u64().unwrap_or(was);
        self.usage.cache_read = u["cache_read_input_tokens"].as_u64().unwrap_or(self.usage.cache_read);
        self.usage.cache_write = u["cache_creation_input_tokens"].as_u64().unwrap_or(self.usage.cache_write);
        self.usage.output = u["output_tokens"].as_u64().unwrap_or(self.usage.output);
        self.usage.input = fresh + self.usage.cache_read + self.usage.cache_write;
    }

    fn finish(mut self) -> Result<Reply, Error> {
        match self.stop.as_str() {
            "end_turn" | "tool_use" => {}
            "max_tokens" => return Err(Error::new(Kind::CutShort, "max_tokens")),
            "model_context_window_exceeded" => return Err(Error::new(Kind::TooLong, "model_context_window_exceeded")),
            "refusal" => return Err(Error::new(Kind::Declined, "refusal")),
            other => return Err(Error::new(Kind::Unexpected, format!("stop reason {}", word(other)))),
        }
        let (mut text, mut calls) = (String::new(), Vec::new());
        for (block, (json, ended)) in self.blocks.iter_mut().zip(&self.json) {
            match block["type"].as_str().unwrap_or("") {
                "text" => text.push_str(block["text"].as_str().unwrap_or("")),
                "tool_use" => {
                    if !ended {
                        return Err(Error::new(Kind::Unexpected, "tool call without an end"));
                    }
                    let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                        return Err(Error::new(Kind::Unexpected, "tool call without a name"));
                    };
                    let (id, name) = (id.to_string(), name.to_string());
                    let args = match serde_json::from_str::<Value>(if json.is_empty() { "{}" } else { json }) {
                        Ok(v) if v.is_object() => Ok(v),
                        _ => Err(json.clone()),
                    };
                    // It must go back as an object, so what cannot be read goes back wrapped, as they document.
                    block["input"] = args.clone().unwrap_or_else(|raw| json!({"INVALID_JSON": raw}));
                    calls.push(ToolCall { id, name, args });
                }
                _ => {}
            }
        }
        // "Use tools" and the calls must agree (D-038).
        if (self.stop == "tool_use") == calls.is_empty() {
            return Err(Error::new(Kind::Unexpected, "stop reason and tool calls disagree"));
        }
        self.blocks.retain(|b| b["type"] != "text" || b["text"] != ""); // an empty text block is refused when sent back
        Ok(Reply { text, calls, usage: self.usage, sealed: self.blocks })
    }
}
