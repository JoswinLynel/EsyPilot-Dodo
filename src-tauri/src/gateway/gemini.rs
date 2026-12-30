//! Google's Gemini Interactions API (aistudio.google.com/docs, read 25 December 2026). Nothing is stored at Google's side
//! (`store: false`), so every request carries the whole conversation.
use super::http::{secret_header, word, Http};
use super::keys::Secret;
use super::{Conversation, Error, Event, Kind, Model, Reply, ToolCall, Turn, Usage};
use reqwest::header::HeaderMap;
use serde_json::{json, Value};

fn headers(key: &Secret) -> Result<HeaderMap, Error> {
    let mut h = HeaderMap::new();
    h.insert("x-goog-api-key", secret_header(key.expose())?);
    Ok(h)
}

/// `{"error": {"code": "snake_case"}}` from the Interactions API, `{"error": {"code": 400, "status": "UPPER_CASE",
/// "details": [{"reason": …}]}}` from what stands in front of it, and that inside a list for a streaming request.
/// Their messages are never matched and never logged.
fn read_error(v: &Value) -> (Option<Kind>, String) {
    let e = if v.is_array() { &v[0]["error"] } else { &v["error"] };
    let code = e["code"].as_str().or(e["status"].as_str()).unwrap_or("").to_lowercase();
    let reason = e["details"].as_array().and_then(|d| d.iter().find_map(|d| d["reason"].as_str())).unwrap_or("");
    let kind = if reason.starts_with("API_KEY_") {
        Some(Kind::Key) // a wrong key is a 400 INVALID_ARGUMENT with this reason, not a 401
    } else {
        match code.as_str() {
            "authentication" | "unauthenticated" => Some(Kind::Key),
            "payment_required" => Some(Kind::NoCredit),
            "permission_denied" | "failed_precondition" => Some(Kind::Account),
            "quota_exceeded" => Some(Kind::Limit),
            "not_found" | "model_not_found" => Some(Kind::ModelUnavailable),
            "rate_limit_exceeded" | "too_many_requests" | "resource_exhausted" | "api_error" | "internal" | "service_unavailable" | "unavailable"
            | "deadline_exceeded" | "gateway_timeout" | "aborted" => Some(Kind::Busy),
            "safety" | "recitation" | "language" | "prohibited_content" | "spii" | "blocklist" | "content_blocked" => Some(Kind::Declined),
            _ => None,
        }
    };
    (kind, format!("{code} {reason}"))
}

/// The list also holds models for pictures, speech, music and live calls, and nothing in it says which can use tools:
/// the connection test finds out. The names below are those it could never pass, and generations Google has replaced
/// (Argon is still listed, but was shut down on 15 December 2026).
fn for_tasks(id: &str) -> bool {
    const OTHER: [&str; 14] =
        ["image", "banana", "tts", "live", "audio", "embedding", "robotics", "transcribe", "omni", "decision", "computer-use", "customtools", "latest", "argon"];
    id.starts_with("gemini-") && !id.starts_with("gemini-1") && !id.starts_with("gemini-2") && !OTHER.iter().any(|o| id.contains(o))
}

pub async fn models(http: &Http, key: &Secret) -> Result<Vec<Model>, Error> {
    let v = http.get("/v1beta/models?pageSize=1000", headers(key)?, read_error).await?;
    let list = v["models"].as_array().ok_or_else(|| Error::new(Kind::Unexpected, "no model list"))?;
    Ok(list
        .iter()
        .filter_map(|m| {
            let id = m["name"].as_str()?.trim_start_matches("models/").to_string();
            let writes = m["supportedGenerationMethods"].as_array()?.iter().any(|g| g == "generateContent");
            (writes && for_tasks(&id)).then(|| Model {
                name: m["displayName"].as_str().unwrap_or(&id).to_string(),
                id,
                context: m["inputTokenLimit"].as_u64(),
                max_output: m["outputTokenLimit"].as_u64(),
            })
        })
        .collect())
}

pub async fn send(http: &Http, key: &Secret, c: &Conversation, max_output: u32, on: &mut impl FnMut(Event), used: &mut Option<Usage>) -> Result<Reply, Error> {
    let mut events = http.stream("/v1beta/interactions", headers(key)?, &body(c, max_output), read_error).await?;
    let mut a = Assembly::default();
    while let Some(data) = events.next().await? {
        let ended = a.feed(&data, on);
        *used = Some(a.usage);
        if ended? {
            // One more event says it is done; reading to the end lets the next turn reuse the connection.
            let rest = async { while let Ok(Some(_)) = events.next().await {} };
            let _ = tokio::time::timeout(std::time::Duration::from_millis(200), rest).await;
            return a.finish();
        }
    }
    Err(Error::new(Kind::Network, "reply ended early"))
}

fn body(c: &Conversation, max_output: u32) -> Value {
    let text = |t: &str| json!([{"type": "text", "text": t}]);
    let mut input: Vec<Value> = Vec::new();
    for t in &c.turns {
        match t {
            Turn::Person(words) => input.push(json!({"type": "user_input", "content": text(words)})),
            Turn::Model(steps) => input.extend(steps.iter().cloned()),
            Turn::Results(results) => input.extend(results.iter().map(|r| {
                json!({"type": "function_result", "name": r.name, "call_id": r.call_id, "is_error": r.is_error, "result": text(&r.content)})
            })),
        }
    }
    // Google caches the unchanged start of a conversation by itself.
    let mut b = json!({"model": c.model, "store": false, "stream": true, "input": input, "generation_config": {"max_output_tokens": max_output}});
    if let Some(level) = c.effort {
        b["generation_config"]["thinking_level"] = level.into();
    }
    if !c.system.is_empty() {
        b["system_instruction"] = c.system.as_str().into();
    }
    if !c.tools.is_empty() {
        b["tools"] = c.tools.iter().map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.schema})).collect();
    }
    b
}

/// Puts a reply together from its events.
#[derive(Default)]
struct Assembly {
    steps: Vec<Value>,
    /// Per step: the tool arguments so far, and whether the step has ended.
    json: Vec<(String, bool)>,
    status: String,
    usage: Usage,
}

impl Assembly {
    /// Returns true when the reply is complete.
    fn feed(&mut self, data: &str, on: &mut impl FnMut(Event)) -> Result<bool, Error> {
        let bad = |what: &str| Error::new(Kind::Unexpected, what);
        let v: Value = serde_json::from_str(data).map_err(|_| bad("event is not JSON"))?;
        let at = v["index"].as_u64().unwrap_or(u64::MAX) as usize;
        match v["event_type"].as_str().unwrap_or("") {
            "step.start" => {
                if at != self.steps.len() {
                    return Err(bad("steps out of order"));
                }
                if v["step"]["type"] == "model_output" {
                    for t in v["step"]["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()) {
                        on(Event::Text(t.into()));
                    }
                }
                self.steps.push(v["step"].clone());
                self.json.push(Default::default());
            }
            "step.delta" => {
                let step = self.steps.get_mut(at).ok_or_else(|| bad("piece of an unknown step"))?;
                let d = &v["delta"];
                match d["type"].as_str().unwrap_or("") {
                    "text" => {
                        let piece = d["text"].as_str().unwrap_or("");
                        add_text(&mut step["content"], piece);
                        on(Event::Text(piece.into()));
                    }
                    "thought_summary" => add_text(&mut step["summary"], d["content"]["text"].as_str().unwrap_or("")),
                    "thought_signature" => step["signature"] = d["signature"].clone(),
                    "arguments_delta" => self.json[at].0.push_str(d["arguments"].as_str().unwrap_or("")),
                    _ => {}
                }
            }
            "step.stop" => self.json.get_mut(at).ok_or_else(|| bad("end of an unknown step"))?.1 = true,
            "interaction.completed" => {
                let n = |name: &str| v["interaction"]["usage"][name].as_u64().unwrap_or(0);
                self.status = v["interaction"]["status"].as_str().unwrap_or("").into();
                self.usage = Usage {
                    input: n("total_input_tokens") + n("total_tool_use_tokens"),
                    output: n("total_output_tokens") + n("total_thought_tokens"), // reasoning is counted apart and paid as output
                    cache_read: n("total_cached_tokens"),
                    cache_write: 0,
                };
                return Ok(true);
            }
            "error" => {
                let (kind, words) = read_error(&v);
                return Err(Error::new(kind.unwrap_or(Kind::Unexpected), format!("in the reply: {}", word(&words))));
            }
            _ => {} // created, status updates, and event types newer than this code
        }
        Ok(false)
    }

    fn finish(mut self) -> Result<Reply, Error> {
        match self.status.as_str() {
            "completed" | "requires_action" => {}
            "incomplete" => return Err(Error::new(Kind::CutShort, "incomplete")),
            other => return Err(Error::new(Kind::Unexpected, format!("status {}", word(other)))),
        }
        let (mut text, mut calls) = (String::new(), Vec::new());
        for (step, (json, ended)) in self.steps.iter_mut().zip(&self.json) {
            match step["type"].as_str().unwrap_or("") {
                "model_output" => text.extend(step["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str())),
                "function_call" => {
                    if !ended {
                        return Err(Error::new(Kind::Unexpected, "tool call without an end"));
                    }
                    let (Some(id), Some(name)) = (step["id"].as_str(), step["name"].as_str()) else {
                        return Err(Error::new(Kind::Unexpected, "tool call without a name"));
                    };
                    let (id, name) = (id.to_string(), name.to_string());
                    let args = if json.is_empty() { Ok(step["arguments"].clone()) } else { serde_json::from_str(json).map_err(|_| json.clone()) };
                    let args = args.and_then(|v: Value| if v.is_object() { Ok(v) } else { Err(v.to_string()) });
                    // It must go back as an object, so what cannot be read goes back wrapped.
                    step["arguments"] = args.clone().unwrap_or_else(|raw| json!({"INVALID_JSON": raw}));
                    calls.push(ToolCall { id, name, args });
                }
                _ => {}
            }
        }
        // "Use tools" and the calls must agree (D-038).
        if (self.status == "requires_action") == calls.is_empty() {
            return Err(Error::new(Kind::Unexpected, "status and tool calls disagree"));
        }
        self.steps.retain(|s| s["type"] != "model_output" || s["content"].as_array().is_some_and(|c| !c.is_empty()));
        Ok(Reply { text, calls, usage: self.usage, sealed: self.steps })
    }
}

/// Adds to the last text of a content list, making the list or the text if there is none yet.
fn add_text(list: &mut Value, piece: &str) {
    if piece.is_empty() {
        return;
    }
    if !list.is_array() {
        *list = json!([]);
    }
    let list = list.as_array_mut().expect("made above");
    match list.last_mut().and_then(|l| l.get_mut("text")) {
        Some(Value::String(t)) => t.push_str(piece),
        _ => list.push(json!({"type": "text", "text": piece})),
    }
}
