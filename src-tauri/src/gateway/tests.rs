//! The gateway against a small server on this PC that answers, fails and stalls as told. Its replies are written by
//! hand: they test our side of the connection and say nothing about the real providers.
use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const TOOLS: &str = include_str!("samples/anthropic-tools.sse");

#[derive(Clone)]
pub enum Act {
    Send(Vec<u8>),
    Wait(u64),
    /// Notes when the other side closes the connection.
    WatchClose,
}

pub struct Server {
    pub address: String,
    /// Each request as received, and "closed".
    seen: Arc<Mutex<Vec<(Instant, String)>>>,
}

impl Server {
    pub fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().iter().map(|s| s.1.clone()).filter(|s| s != "closed").collect()
    }
}

/// One connection per answer, in order, each on its own thread; then nobody listens any more.
pub fn serve(answers: Vec<Vec<Act>>) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for acts in answers {
            let (mut s, _) = l.accept().unwrap();
            let log = log.clone();
            std::thread::spawn(move || {
                let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let length = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok()).unwrap_or(0);
                    if n == 0 || text.find("\r\n\r\n").is_some_and(|i| got.len() >= i + 4 + length) {
                        log.lock().unwrap().push((Instant::now(), text));
                        break;
                    }
                }
                for a in acts {
                    match a {
                        Act::Send(b) => {
                            let _ = s.write_all(&b);
                        }
                        Act::Wait(ms) => std::thread::sleep(Duration::from_millis(ms)),
                        Act::WatchClose => {
                            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                            if matches!(s.read(&mut buf), Ok(0)) || s.write_all(b"x").is_err() {
                                log.lock().unwrap().push((Instant::now(), "closed".into()));
                            }
                        }
                    }
                }
            });
        }
    });
    Server { address, seen }
}

pub fn ok(body: &str) -> Vec<Act> {
    vec![Act::Send(format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{body}").into_bytes())]
}

fn fail(status: u16, headers: &str, body: &str) -> Vec<Act> {
    vec![Act::Send(format!("HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).into_bytes())]
}

fn error(status: u16, kind: &str) -> Vec<Act> {
    fail(status, "request-id: req_123\r\n", &format!(r#"{{"type":"error","error":{{"type":"{kind}","message":"quotes invented-key-abcd"}}}}"#))
}

const KEY: &str = "invented-key-abcd";

fn provider(address: &str) -> Provider {
    provider_of(Service::Anthropic, address)
}

fn provider_of(service: Service, address: &str) -> Provider {
    let limits = http::Limits { connect: Duration::from_secs(2), silence: Duration::from_millis(400) };
    let mut http = Http::new(address, limits).unwrap();
    http.backoff = Duration::from_millis(10);
    Provider { service, http, key: Secret::new(KEY.into()).unwrap(), used: Box::new(|_, _| {}) }
}

type Bills = Arc<Mutex<Vec<(String, Usage)>>>;

/// Also keeps what each request is said to have used.
fn billed(service: Service, address: &str) -> (Provider, Bills) {
    let bills = Bills::default();
    let b = bills.clone();
    (Provider { used: Box::new(move |m, u| b.lock().unwrap().push((m.into(), u))), ..provider_of(service, address) }, bills)
}

fn conversation() -> Conversation {
    let tool = Tool { name: "check".into(), description: "Checks a word".into(), schema: serde_json::json!({"type": "object"}) };
    let mut c = Conversation::new(Service::Anthropic, "claude-haiku-5-5", "Be brief.", vec![tool]);
    c.person("Say the word");
    c
}

/// Sends once; the reply and the events seen on the way.
fn send(p: &Provider, c: &Conversation) -> (Result<Reply, Error>, Vec<Event>) {
    let (_keep, stop) = watch::channel(false);
    let mut seen = Vec::new();
    let r = tauri::async_runtime::block_on(p.send(c, 1000, |e| seen.push(e), stop));
    (r, seen)
}

fn kind(answers: Vec<Vec<Act>>) -> (Kind, String, usize) {
    let s = serve(answers);
    let e = send(&provider(&s.address), &conversation()).0.unwrap_err();
    (e.kind, e.detail, s.requests().len())
}

#[test]
fn a_reply_with_tools_arrives_whole_and_goes_back_unchanged() {
    let s = serve(vec![ok(TOOLS), ok(TOOLS)]);
    let p = provider(&s.address);
    let mut c = conversation();
    let (r, seen) = send(&p, &c);
    let r = r.unwrap();
    assert_eq!(r.text, "Opening the café list 😀");
    assert_eq!(seen, [Event::Text("Opening the caf".into()), Event::Text("é list 😀".into())]);
    assert_eq!(r.calls.len(), 2);
    assert_eq!(r.calls[0], ToolCall { id: "toolu_1".into(), name: "check".into(), args: Ok(serde_json::json!({"word": "moss"})) });
    assert_eq!(r.calls[1].args, Ok(serde_json::json!({})), "a tool without arguments");
    assert_eq!(r.usage, Usage { input: 625, output: 89, cache_read: 0, cache_write: 600 });

    c.reply(&r);
    c.results(vec![ToolResult { call_id: "toolu_1".into(), name: "check".into(), content: "yes".into(), is_error: false }, ToolResult { call_id: "toolu_2".into(), name: "check".into(), content: "no clock".into(), is_error: true }]);
    send(&p, &c).0.unwrap();
    let bodies: Vec<Value> = s.requests().iter().map(|r| serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap()).collect();
    for same in ["model", "system", "tools"] {
        assert_eq!(bodies[0][same], bodies[1][same]);
    }
    let sent = &bodies[1]["messages"];
    assert_eq!(sent[0], bodies[0]["messages"][0], "the start of the conversation changed");
    assert_eq!(sent[1]["content"][0], serde_json::json!({"type": "thinking", "thinking": "", "signature": "EqQBCgIYAhIM1gbcDa9GJwZA2b3hGgxB/+=="}));
    assert_eq!(sent[1]["content"][2]["input"], serde_json::json!({"word": "moss"}));
    // Compared as text: a tool call whose fields come back in another order is a changed conversation.
    let order = |args: &str| {
        let s = serve(vec![ok(&TOOLS.replace(r#""partial_json":"ss\"}"}"#, &format!(r#""partial_json":"ss\", {args}"}}"#))), ok(TOOLS)]);
        let (p, mut c) = (provider(&s.address), conversation());
        let r = send(&p, &c).0.unwrap();
        c.reply(&r);
        c.results(vec![]);
        send(&p, &c).0.unwrap();
        s.requests()[1].clone()
    };
    assert!(order(r#"\"b\": 1.0, \"a\": 2}"#).contains(r#""input":{"word":"moss","b":1.0,"a":2}"#));
    assert_eq!(sent[2]["content"][1], serde_json::json!({"type": "tool_result", "tool_use_id": "toolu_2", "content": "no clock", "is_error": true}));
    assert!(s.requests()[0].contains(&format!("x-api-key: {KEY}")) && s.requests()[0].contains("anthropic-version: 2026-10-21"));
}

#[test]
fn events_survive_being_cut_at_every_byte() {
    let read = |pieces: &[&[u8]]| {
        let (mut l, mut all) = (http::Lines::default(), Vec::new());
        for p in pieces {
            l.buffer.extend_from_slice(p);
            while let Some(e) = l.event() {
                all.push(e);
            }
        }
        all
    };
    for text in [TOOLS.replace("\r\n", "\n"), TOOLS.replace("\r\n", "\n").replace('\n', "\r\n")] {
        let whole = read(&[text.as_bytes()]);
        assert_eq!(whole.len(), 19);
        for i in 0..text.len() {
            let (a, b) = text.as_bytes().split_at(i);
            assert_eq!(read(&[a, b]), whole, "cut at {i}");
        }
        assert_eq!(read(&text.as_bytes().chunks(1).collect::<Vec<_>>()), whole);
    }
    assert_eq!(read(&[b": note\ndata: a\ndata:b\n\n\n\ndata: lost"]), ["a\nb"], "comments, two lines, and an event without its end");
}

#[test]
fn each_failure_has_its_own_kind_and_only_passing_ones_are_retried() {
    let five = |f: fn() -> Vec<Act>| (0..5).map(|_| f()).collect::<Vec<_>>();
    for (answers, want, requests) in [
        (five(|| error(401, "authentication_error")), Kind::Key, 1),
        (five(|| error(402, "billing_error")), Kind::NoCredit, 1),
        (five(|| fail(429, "", r#"{"error":{"type":"rate_limit_error","details":{"error_code":"enforced_spend_limit_reached"}}}"#)), Kind::NoCredit, 1),
        (five(|| error(404, "not_found_error")), Kind::ModelUnavailable, 1),
        (five(|| error(413, "request_too_large")), Kind::TooLong, 1),
        (five(|| error(400, "invalid_request_error")), Kind::Rejected, 1),
        (five(|| error(429, "rate_limit_error")), Kind::Busy, 3),
        (five(|| error(529, "overloaded_error")), Kind::Busy, 3),
        (five(|| fail(503, "", "<html>not JSON</html>")), Kind::Busy, 3),
        (five(|| fail(500, "x-should-retry: false\r\n", "")), Kind::Busy, 1),
        (five(|| fail(429, "retry-after: 3600\r\n", "")), Kind::Busy, 1),
        (five(|| ok("data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}\n\n")), Kind::Busy, 3),
        (five(|| vec![Act::Wait(1500)]), Kind::Silent, 3),
        (five(|| ok(&TOOLS[..TOOLS.len() / 2])), Kind::Network, 3),
        (five(|| ok("data: nonsense\n\n")), Kind::Unexpected, 1),
    ] {
        let (k, detail, n) = kind(answers);
        assert_eq!((k, n), (want, requests), "{detail}");
        assert!(!detail.contains("invented"), "the provider's message reached the log: {detail}");
    }
    assert_eq!(kind(vec![error(400, "invalid_request_error")]).1, "400 invalid_request_error  req_123");
}

#[test]
fn a_named_wait_is_kept_and_a_retried_reply_starts_again() {
    let s = serve(vec![fail(429, "retry-after: 1\r\n", ""), ok(&TOOLS[..TOOLS.find("event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2").unwrap()]), ok(TOOLS)]);
    let (r, seen) = send(&provider(&s.address), &conversation());
    assert_eq!(r.unwrap().text, "Opening the café list 😀", "nothing of the lost reply is left in the new one");
    assert_eq!(seen[0], Event::Restarted);
    assert_eq!(seen.iter().filter(|e| **e == Event::Restarted).count(), 2);
    let at: Vec<Instant> = s.seen.lock().unwrap().iter().map(|s| s.0).collect();
    assert!(at[1] - at[0] >= Duration::from_secs(1), "waited {:?}", at[1] - at[0]);
}

#[test]
fn tools_are_never_handed_over_from_a_reply_that_did_not_end_with_them() {
    for (stop, want) in [("max_tokens", Kind::CutShort), ("refusal", Kind::Declined), ("model_context_window_exceeded", Kind::TooLong), ("end_turn", Kind::Unexpected), ("schema_enforcement_failed", Kind::Unexpected), ("something_new", Kind::Unexpected)] {
        let body = TOOLS.replace(r#""stop_reason":"tool_use""#, &format!(r#""stop_reason":"{stop}""#));
        assert_eq!(kind(vec![ok(&body)]).0, want, "{stop}");
    }
    let open = TOOLS.replace(r#"{"type":"content_block_stop","index":2}"#, r#"{"type":"ping"}"#);
    assert_eq!(kind(vec![ok(&open)]).0, Kind::Unexpected, "a call that never ended");
}

#[test]
fn unreadable_arguments_come_back_as_an_error_not_a_call() {
    for (cut, raw) in [(r#"ss"}"#, r#"{"word": "moss"#), (r#"ss"} x"#, r#"{"word": "moss"} x"#)] {
        let json = |s: &str| s.replace('"', "\\\"");
        let end = if cut.ends_with('x') { json(cut) } else { "ss".into() };
        let s = serve(vec![ok(&TOOLS.replace(&json(r#"ss"}"#), &end))]);
        let r = send(&provider(&s.address), &conversation()).0.unwrap();
        assert_eq!(r.calls[0].args, Err(raw.to_string()));
        assert_eq!(r.sealed[2]["input"], serde_json::json!({"INVALID_JSON": raw}));
    }
}

#[test]
fn stopping_closes_the_connection_at_once_and_nothing_follows() {
    let mut acts = ok(TOOLS.split("event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}").next().unwrap());
    acts.push(Act::WatchClose);
    let s = serve(vec![acts]);
    let (p, bills) = billed(Service::Anthropic, &s.address);
    let c = conversation();
    let (tx, stop) = watch::channel(false);
    let pressed = Mutex::new(None);
    let mut seen = 0;
    let r = tauri::async_runtime::block_on(p.send(
        &c,
        1000,
        |_| {
            seen += 1;
            if seen == 2 {
                *pressed.lock().unwrap() = Some(Instant::now());
                tx.send(true).unwrap();
            }
        },
        stop,
    ));
    let pressed = pressed.lock().unwrap().unwrap();
    assert!(pressed.elapsed() < Duration::from_millis(100), "took {:?}", pressed.elapsed());
    assert_eq!((r.unwrap_err().kind, seen), (Kind::Stopped, 2));
    assert_eq!(bills.lock().unwrap()[0].1.input, 625, "a stopped reply was sent and is counted");
    assert_eq!(bills.lock().unwrap().len(), 1);
    std::thread::sleep(Duration::from_millis(200));
    let log = s.seen.lock().unwrap();
    let closed = log.iter().find(|s| s.1 == "closed").expect("the connection stayed open").0;
    assert!(closed - pressed < Duration::from_millis(100), "closed after {:?}", closed - pressed);
}

#[test]
fn a_stop_before_sending_sends_nothing_and_a_lost_stop_switch_counts_as_stop() {
    let s = serve(vec![ok(TOOLS)]);
    let p = provider(&s.address);
    let (tx, stop) = watch::channel(true);
    assert_eq!(tauri::async_runtime::block_on(p.send(&conversation(), 10, |_| {}, stop.clone())).unwrap_err().kind, Kind::Stopped);
    tx.send(false).unwrap();
    drop(tx);
    assert_eq!(tauri::async_runtime::block_on(p.send(&conversation(), 10, |_| {}, stop)).unwrap_err().kind, Kind::Stopped);
    assert!(s.requests().is_empty());
}

#[test]
fn a_key_goes_only_to_the_address_it_was_given_for() {
    for (address, want) in [
        ("https://api.example.com", Some(false)),
        ("http://127.0.0.1:8080", Some(true)),
        ("http://localhost:1", Some(true)),
        ("http://api.example.com", None),
        ("http://127.0.0.1.example.com", None),
        ("http://localhost@example.com", None),
        ("https://name:word@example.com", None),
        ("ftp://127.0.0.1", None),
        ("file:///C:/x", None),
        ("nonsense", None),
    ] {
        assert_eq!(http::allowed(address), want, "{address}");
    }
    let other = serve(vec![ok(TOOLS)]);
    let first = serve(vec![fail(307, &format!("location: {}/v1/messages\r\n", other.address), "")]);
    assert_eq!(send(&provider(&first.address), &conversation()).0.unwrap_err().kind, Kind::Unexpected);
    assert!(other.requests().is_empty(), "the redirect was followed");
}

#[test]
fn the_model_list_is_read_and_a_refused_key_says_so() {
    let list = r#"{"data":[{"id":"claude-haiku-5-5","display_name":"Claude Haiku 5.5","max_input_tokens":1000000,"max_tokens":128000,"new_field":1},{"id":"other","max_input_tokens":null}],"has_more":false}"#;
    let s = serve(vec![fail(200, "", list), error(401, "authentication_error")]);
    let p = provider(&s.address);
    let (_keep, stop) = watch::channel(false);
    let models = tauri::async_runtime::block_on(p.models(stop.clone())).unwrap();
    assert_eq!(models[0], Model { id: "claude-haiku-5-5".into(), name: "Claude Haiku 5.5".into(), context: Some(1_000_000), max_output: Some(128_000) });
    assert_eq!(models[1].name, "other");
    let e = tauri::async_runtime::block_on(p.models(stop)).unwrap_err();
    assert_eq!(e.kind, Kind::Key);
    assert!(!format!("{e} {e:?}").contains("invented"));
}

pub const GEMINI: &str = include_str!("samples/gemini-tools.sse");

fn gemini() -> Conversation {
    let tool = Tool { name: "look_up".into(), description: "Looks up".into(), schema: serde_json::json!({"type": "object"}) };
    let mut c = Conversation::new(Service::Gemini, "gemini-helium", "Be brief.", vec![tool]);
    c.person("Look it up");
    c
}

fn sent(s: &Server, i: usize) -> Value {
    serde_json::from_str(s.requests()[i].split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn gemini_reply_arrives_whole_and_goes_back_unchanged() {
    let s = serve(vec![ok(GEMINI), ok(GEMINI)]);
    let p = provider_of(Service::Gemini, &s.address);
    let mut c = gemini();
    let (r, seen) = send(&p, &c);
    let r = r.unwrap();
    assert_eq!(r.text, "Looking up the café 😀");
    assert_eq!(seen, [Event::Text("Looking up the caf".into()), Event::Text("é 😀".into())]);
    assert_eq!(r.calls[0], ToolCall { id: "call_1".into(), name: "look_up".into(), args: Ok(serde_json::json!({"entry": "garden"})) });
    assert_eq!((r.calls.len(), &r.calls[1].args), (2, &Ok(serde_json::json!({}))));
    assert_eq!(r.usage, Usage { input: 138, output: 161, cache_read: 30, cache_write: 0 });

    c.reply(&r);
    c.results(vec![ToolResult { call_id: "call_1".into(), name: "look_up".into(), content: "moss".into(), is_error: false }]);
    send(&p, &c).0.unwrap();
    let (first, second) = (sent(&s, 0), sent(&s, 1));
    for b in [&first, &second] {
        assert_eq!((&b["store"], &b["stream"], &b["system_instruction"]), (&false.into(), &true.into(), &"Be brief.".into()));
        assert_eq!(b["tools"][0]["type"], "function");
        assert_eq!(b["generation_config"]["max_output_tokens"], 1000);
    }
    assert_eq!(
        second["input"],
        serde_json::json!([
            first["input"][0],
            {"type": "thought", "signature": "CiQB/+sig=="},
            {"type": "model_output", "content": [{"type": "text", "text": "Looking up the café 😀"}]},
            {"id": "call_1", "signature": "CallSig==", "type": "function_call", "name": "look_up", "arguments": {"entry": "garden"}},
            {"id": "call_2", "type": "function_call", "name": "look_up", "arguments": {}},
            {"type": "function_result", "name": "look_up", "call_id": "call_1", "is_error": false, "result": [{"type": "text", "text": "moss"}]},
        ])
    );
    let head = s.requests()[0].clone();
    assert!(head.starts_with("POST /v1beta/interactions HTTP") && head.contains(&format!("x-goog-api-key: {KEY}")), "{head}");
}

#[test]
fn gemini_failures_have_their_own_kind() {
    // The first two are what Google really answered an invented key on 25 December 2026; the rest follow its error page.
    let front = r#"{"error":{"code":400,"message":"quotes invented-key-abcd","status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"},{"locale":"en-US"}]}}"#;
    let own = |code: &str| format!(r#"{{"error":{{"code":"{code}","message":"quotes invented-key-abcd"}}}}"#);
    for (status, body, want, requests) in [
        (400, front.to_string(), Kind::Key, 1),
        (400, format!("[{front}]"), Kind::Key, 1),
        (401, own("authentication"), Kind::Key, 1),
        (402, own("payment_required"), Kind::NoCredit, 1),
        (403, own("permission_denied"), Kind::Account, 1),
        (400, own("failed_precondition"), Kind::Account, 1),
        (404, own("model_not_found"), Kind::ModelUnavailable, 1),
        (400, own("invalid_request"), Kind::Rejected, 1),
        (429, own("quota_exceeded"), Kind::Limit, 1),
        (429, own("rate_limit_exceeded"), Kind::Busy, 3),
        (503, own("service_unavailable"), Kind::Busy, 3),
        (200, String::new(), Kind::Network, 3),
        (200, format!("data: {{\"event_type\":\"error\",{}\n\n", &own("deadline_exceeded")[1..]), Kind::Busy, 3),
        (200, format!("data: {{\"event_type\":\"error\",{}\n\n", &own("safety")[1..]), Kind::Declined, 1),
        (200, GEMINI.replace("requires_action", "incomplete"), Kind::CutShort, 1),
        (200, GEMINI.replace("requires_action", "completed"), Kind::Unexpected, 1),
        (200, GEMINI.replace("requires_action", "failed"), Kind::Unexpected, 1),
        (200, GEMINI.replace(r#"{"index":3,"event_type":"step.stop"}"#, r#"{"event_type":"new"}"#), Kind::Unexpected, 1),
    ] {
        let s = serve((0..4).map(|_| if status == 200 { ok(&body) } else { fail(status, "", &body) }).collect());
        let e = send(&provider_of(Service::Gemini, &s.address), &gemini()).0.unwrap_err();
        assert_eq!((e.kind, s.requests().len()), (want, requests), "{status} {body}");
        assert!(!format!("{e} {e:?}").contains("invented"), "the provider's message got out: {e:?}");
    }
}

#[test]
fn gemini_model_list_leaves_out_what_cannot_do_tasks() {
    let m = |id: &str, name: &str, method: &str| format!(r#"{{"name":"models/{id}","displayName":"{name}","inputTokenLimit":1048576,"outputTokenLimit":65536,"supportedGenerationMethods":["{method}"]}}"#);
    let list = [
        m("gemini-helium", "Gemini Helium", "generateContent"),
        m("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite", "generateContent"),
        m("gemini-3.8-flash-tts", "Speech", "generateContent"),
        m("gemini-nano-banana-3", "Pictures", "generateContent"),
        m("gemini-live-1", "Live", "bidiGenerateContent"),
        m("gemini-2.5-flash", "Old", "generateContent"),
        m("gemini-flash-latest", "Changes by itself", "generateContent"),
        m("gemini-4-argon", "Shut down", "generateContent"),
        m("gemma-4-31b-it", "Gemma", "generateContent"),
        m("gemini-embedding-2", "Embedding", "embedContent"),
    ];
    let s = serve(vec![fail(200, "", &format!(r#"{{"models":[{}]}}"#, list.join(",")))]);
    let (_keep, stop) = watch::channel(false);
    let models = tauri::async_runtime::block_on(provider_of(Service::Gemini, &s.address).models(stop)).unwrap();
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gemini-helium", "gemini-3.5-flash-lite"]);
    assert_eq!((models[0].name.as_str(), models[0].context), ("Gemini Helium", Some(1_048_576)));
}

#[test]
fn the_connection_test_believes_only_a_tool_that_was_used() {
    let call = |entry: &str| {
        let whole = GEMINI.replace("gar", &entry[..3]).replace("den", &entry[3..]);
        // The sample's second call has no entry and would never count.
        let (head, tail) = whole.split_once("event: step.start\ndata: {\"index\":3").unwrap_or((&whole, ""));
        format!("{head}{}", &tail[tail.find("event: interaction.completed").unwrap_or(0)..])
    };
    let says = |words: &str| {
        format!(
            "data: {{\"index\":0,\"step\":{{\"type\":\"model_output\"}},\"event_type\":\"step.start\"}}\n\ndata: {{\"index\":0,\"delta\":{{\"text\":\"{words}\",\"type\":\"text\"}},\"event_type\":\"step.delta\"}}\n\ndata: {{\"index\":0,\"event_type\":\"step.stop\"}}\n\ndata: {{\"interaction\":{{\"status\":\"completed\",\"usage\":{{\"total_input_tokens\":5}}}},\"event_type\":\"interaction.completed\"}}\n\n"
        )
    };
    use check::Step::*;
    for (answers, want, error) in [
        (vec![ok(&call("garden")), ok(&says("moss-4821."))], vec![Answers, UsesTool], None),
        (vec![ok(&call("garden")), ok(&says("I could not find it"))], vec![Answers], None),
        (vec![ok(&call("meadow"))], vec![Answers], None),
        (vec![ok(&says("moss"))], vec![Answers], None),
        (vec![ok(&call("garden")), fail(402, "", r#"{"error":{"code":"payment_required"}}"#)], vec![Answers], Some(Kind::NoCredit)),
        (vec![fail(402, "", "")], vec![], Some(Kind::NoCredit)),
    ] {
        let n = answers.len();
        let s = serve(answers);
        let (_keep, stop) = watch::channel(false);
        let mut steps = Vec::new();
        let (p, bills) = billed(Service::Gemini, &s.address);
        let r = tauri::async_runtime::block_on(check::probe(&p, "gemini-helium", "moss-4821", |x| steps.push(x), stop));
        assert_eq!((steps, r.err().map(|e| e.kind), s.requests().len()), (want.clone(), error, n));
        assert_eq!(bills.lock().unwrap().is_empty(), want.is_empty());
    }
}

#[test]
fn recording_asks_once_each_and_never_saves_the_key() {
    let recorded = |answers| {
        let s = serve(answers);
        let new = || provider_of(Service::Gemini, &s.address);
        (tauri::async_runtime::block_on(record::record(new(), new(), "gemini-helium")), s.requests().len())
    };
    let dir = std::env::temp_dir().join(format!("esypilot-record-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = Secret::new(KEY.into()).unwrap();
    let count = || std::fs::read_dir(&dir).unwrap().count();

    let (all, requests) = recorded((0..20).map(|_| ok(GEMINI)).collect());
    assert_eq!((all.len(), requests), (11, 11));
    assert_eq!((all[0].file.as_str(), all[0].body.as_slice()), ("text.sse", GEMINI.as_bytes()));
    record::save(&dir, &all, &key).unwrap();
    assert_eq!(count(), 12, "eleven replies and the summary");
    assert_eq!(record::search(&[dir.clone()], &key), (12, 0, vec![]));

    // Busy is not tried again here, and without a first reply there is no second question.
    let (busy, requests) = recorded((0..20).map(|_| fail(503, "", &format!(r#"{{"error":{{"code":"unavailable","message":"about {KEY}"}}}}"#))).collect());
    assert_eq!((busy.len(), requests, busy[0].file.as_str()), (7, 7, "text.503.json"));
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    assert!(record::save(&dir, &busy, &key).is_err());
    assert_eq!(count(), 0, "a reply with the key was saved");

    // "invented-key-abcd" in Base64 after 0, 1 and 2 other bytes, made with another program; then plain and UTF-16.
    let wide: Vec<u8> = format!("a{KEY}b").encode_utf16().flat_map(u16::to_le_bytes).collect();
    for (i, text) in [&b"aW52ZW50ZWQta2V5LWFiY2Q="[..], b"eGludmVudGVkLWtleS1hYmNk", b"eHhpbnZlbnRlZC1rZXktYWJjZA==", b"..invented-key-abcd..", &wide].iter().enumerate() {
        std::fs::write(dir.join("one"), text).unwrap();
        assert_eq!(record::search(&[dir.clone()], &key).2.len(), 1, "form {i} was missed");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Real replies (samples/README.md).
macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!("samples/recorded/gemini-3.8-flash/", $name))
    };
}

#[test]
fn recorded_gemini_replies_are_read_right() {
    let garden = || Ok(serde_json::json!({"entry": "garden"}));
    let summary: Value = serde_json::from_str(recorded!("summary.json")).unwrap();
    for (name, body, text, calls) in [
        ("text", recorded!("text.sse"), None, vec![]),
        ("one-tool", recorded!("one-tool.sse"), Some(""), vec![garden()]),
        ("one-tool-answer", recorded!("one-tool-answer.sse"), Some("fern-42"), vec![]),
        ("two-tools", recorded!("two-tools.sse"), Some(""), vec![garden(), Ok(serde_json::json!({"entry": "river"}))]),
        ("two-tools-answer", recorded!("two-tools-answer.sse"), Some("fern-42 pebble-17"), vec![]),
        ("long-1", recorded!("long-1.sse"), Some("6"), vec![]),
        ("long-2", recorded!("long-2.sse"), Some("1"), vec![]),
        ("long-3", recorded!("long-3.sse"), Some("2"), vec![]),
    ] {
        let s = serve(vec![ok(body), ok(body)]);
        let p = provider_of(Service::Gemini, &s.address);
        let mut c = gemini();
        let (r, seen) = send(&p, &c);
        let r = r.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let shown: String = seen.iter().map(|e| if let Event::Text(t) = e { t.as_str() } else { panic!("{name}: {e:?}") }).collect();
        assert_eq!(shown, r.text, "{name}");
        assert!(text.map_or(r.text.contains("oss"), |t| r.text == t), "{name}: {}", r.text);
        assert_eq!(r.calls.iter().map(|c| c.args.clone()).collect::<Vec<_>>(), calls, "{name}");
        let tokens = &summary[format!("{name}.sse")]["tokens"];
        assert_eq!([r.usage.input, r.usage.output, r.usage.cache_read].map(Value::from), [&tokens["sent"], &tokens["received"], &tokens["cached"]].map(Value::clone), "{name}");
        assert_eq!(r.usage.cache_read > 0, name.starts_with("long"), "{name}");

        // Its sealed reasoning goes back exactly as it came.
        let seal = body.split("\"signature\":\"").nth(1).unwrap().split('"').next().unwrap();
        c.reply(&r);
        c.person("Go on");
        send(&p, &c).0.unwrap();
        assert_eq!(sent(&s, 1)["input"][1], serde_json::json!({"type": "thought", "signature": seal}), "{name}");
    }

    // Two real refusals, then what cannot be asked for: a reply cut off and broken arguments, made from a real one.
    let one = recorded!("one-tool.sse");
    let cut = &one[..one.find("event: interaction.completed").unwrap()];
    for (answer, want, requests) in [
        (ok(recorded!("too-long.sse")), Kind::CutShort, 1),
        (fail(400, "", recorded!("refused-key.400.json")), Kind::Key, 1),
        (ok(cut), Kind::Network, 3),
    ] {
        let s = serve((0..3).map(|_| answer.clone()).collect());
        let e = send(&provider_of(Service::Gemini, &s.address), &gemini()).0.unwrap_err();
        assert_eq!((e.kind, s.requests().len()), (want, requests));
    }
    let s = serve(vec![ok(&one.replace(r#"\"garden\"}"#, r#"\"garden"#))]);
    let r = send(&provider_of(Service::Gemini, &s.address), &gemini()).0.unwrap();
    assert_eq!(r.calls[0].args, Err(r#"{"entry":"garden"#.into()));
}

/// The month's total is the sum of the real replies, and a request counts exactly when it may be charged.
#[test]
fn every_request_that_may_be_charged_is_counted_once() {
    let run = |answers: Vec<Vec<Act>>| {
        let s = serve(answers);
        let (p, bills) = billed(Service::Gemini, &s.address);
        let _ = send(&p, &gemini());
        let all = std::mem::take(&mut *bills.lock().unwrap());
        all
    };
    let db = rusqlite::Connection::open_in_memory().unwrap();
    crate::storage::migrate(&db).unwrap();
    let month = || crate::provider::month(&db, "2026-12-25").unwrap();
    for body in [
        recorded!("text.sse"),
        recorded!("one-tool.sse"),
        recorded!("one-tool-answer.sse"),
        recorded!("two-tools.sse"),
        recorded!("two-tools-answer.sse"),
        recorded!("too-long.sse"),
        recorded!("reasoning.sse"),
        recorded!("long-1.sse"),
        recorded!("long-2.sse"),
        recorded!("long-3.sse"),
    ] {
        let bills = run(vec![ok(body)]);
        assert_eq!((bills.len(), bills[0].0.as_str()), (1, "gemini-helium"));
        crate::provider::count(&db, "2026-12-25", &bills[0].0, bills[0].1).unwrap();
    }
    // Added up by hand from summary.json, and 92 and 36 from too-long.sse, which has no line of its own there.
    let sums = crate::provider::Month { sent: 22_313, received: 1_591, cached: 15_066, uncounted: 0 };
    assert_eq!(month(), sums);

    // Cut off, then asked again: the lost reply has no count, the second one does.
    let one = recorded!("one-tool.sse");
    let bills = run(vec![ok(&one[..900]), ok(one)]);
    assert_eq!(bills.iter().map(|b| b.1.input).collect::<Vec<_>>(), [0, 103]);
    crate::provider::count(&db, "2026-12-25", &bills[0].0, bills[0].1).unwrap();
    assert_eq!(month(), crate::provider::Month { uncounted: 1, ..sums });

    // Never charged: an error, no connection, silence before the first piece.
    for answers in [vec![fail(400, "", recorded!("refused-key.400.json"))], (0..3).map(|_| fail(503, "", "")).collect(), vec![], (0..3).map(|_| vec![Act::Wait(1500)]).collect()] {
        assert_eq!(run(answers), []);
    }
}
