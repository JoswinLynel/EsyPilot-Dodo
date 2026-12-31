//! A stand-in for Google on this PC: sign-in, Gmail and contacts through its servers for AI programs, as Google's pages
//! describe them. It keeps
//! everything it receives and fails when told to. It shows that EsyPilot keeps its side; only step 3 shows Google's.
use super::Google;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Url;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const ID: &str = "123-invented.apps.googleusercontent.com";
pub const SECRET: &str = "invented-secret-code";
pub const ME: &str = "test.account@example.com";
pub const ALL: &str = "openid email https://www.googleapis.com/auth/gmail.send https://www.googleapis.com/auth/gmail.drafts.create https://www.googleapis.com/auth/contacts.readonly";

#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// Refuses with this status and reason; nothing is done.
    Status(u16, &'static str),
    /// Refuses with a sentence only, inside a reply that otherwise looks like a success.
    Sentence(&'static str),
    /// Closes the connection without doing anything.
    Dropped,
    /// Does it, then closes the connection without an answer.
    Lost,
    /// Does it, but never answers.
    Mute,
    /// Takes it, does nothing and never answers.
    Stuck,
    /// Closes the connection at once and does it this many milliseconds later.
    Later(u64),
    /// Does it and answers without a result.
    Vague,
}

#[derive(Default)]
pub struct World {
    /// What the person ticks on Google's page.
    pub scope: String,
    /// Sign-ins begun: code, challenge, address to come back to.
    codes: HashMap<String, (String, String)>,
    pub pass: Option<String>,
    pub tokens: Vec<String>,
    made: usize,
    pub lasts: u64,
    pub drafts: Vec<Value>,
    pub sent: Vec<Value>,
    pub contacts: Vec<Value>,
    /// Addresses the person has allowed for good.
    allowed: Vec<String>,
    /// Questions still open: Google's note and the email it was about.
    open: HashMap<String, Value>,
    /// Answers come as events instead of plain JSON.
    pub events: bool,
    /// Searches answered with nobody although there is somebody.
    pub asleep: usize,
    /// Request lines with bodies.
    pub seen: Vec<(String, Vec<u8>)>,
    /// The next request whose line contains the word fails like this.
    pub faults: VecDeque<(&'static str, Fault)>,
}

#[derive(Clone)]
pub struct Standin {
    pub google: Google,
    pub world: Arc<Mutex<World>>,
}

pub fn person(name: &str, address: &str) -> Value {
    json!({ "name": name, "email": address })
}

impl Standin {
    pub fn new() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let at = format!("http://127.0.0.1:{port}");
        let google = Google { signin: format!("{at}/o/oauth2/v2/auth"), tokens: at.clone(), mail: format!("{at}/gmail"), people: format!("{at}/people"), slot: format!("google-{port}"), patience: Duration::from_millis(600), settle: Duration::from_millis(150) };
        let s = Standin { google, world: Arc::new(Mutex::new(World { scope: ALL.into(), lasts: 3600, ..World::default() })) };
        let world = s.world.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let world = world.clone();
                std::thread::spawn(move || serve(c, &world));
            }
        });
        s
    }

    pub fn fault(&self, word: &'static str, f: Fault) {
        self.world.lock().unwrap().faults.push_back((word, f));
    }

    /// The person ticks everything in `scope` on Google's page. Gives the address the browser is led back to.
    pub fn allow(&self, page: &str) -> String {
        let q: HashMap<String, String> = Url::parse(page).unwrap().query_pairs().into_owned().collect();
        assert_eq!((q["client_id"].as_str(), q["response_type"].as_str(), q["code_challenge_method"].as_str(), q["scope"].as_str()), (ID, "code", "S256", ALL));
        let mut w = self.world.lock().unwrap();
        let code = format!("4/invented code+{}", w.codes.len()); // signs that must be carried over correctly
        w.codes.insert(code.clone(), (q["code_challenge"].clone(), q["redirect_uri"].clone()));
        Url::parse_with_params(&q["redirect_uri"], [("state", q["state"].as_str()), ("code", &code), ("scope", ALL)]).unwrap().into()
    }

    /// Requests whose line contains `word`.
    pub fn count(&self, word: &str) -> usize {
        self.world.lock().unwrap().seen.iter().filter(|s| s.0.contains(word)).count()
    }
}

fn serve(mut c: TcpStream, world: &Mutex<World>) {
    loop {
        let (mut got, mut buf) = (Vec::new(), [0u8; 65536]);
        let (head, body) = loop {
            if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8(got[..i].to_vec()).unwrap();
                let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok()).unwrap_or(0);
                while got.len() < i + 4 + length {
                    match c.read(&mut buf) {
                        Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                break (head, got[i + 4..].to_vec());
            }
            match c.read(&mut buf) {
                Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                _ => return,
            }
        };
        let mut line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string();
        if let Some(tool) = head.lines().find_map(|l| l.strip_prefix("mcp-name: ")) {
            line += &format!(" {tool}");
        }
        let fault = {
            let mut w = world.lock().unwrap();
            w.seen.push((line.clone(), body.clone()));
            let i = w.faults.iter().position(|f| line.contains(f.0));
            i.and_then(|i| w.faults.remove(i)).map(|f| f.1)
        };
        let act = || world.lock().unwrap().act(&line, &head, &body);
        let (status, answer) = match fault {
            None => act(),
            Some(Fault::Status(s, reason)) => refuse(s, reason),
            Some(Fault::Sentence(text)) => (200, json!({ "id": 1, "jsonrpc": "2.0", "result": { "isError": true, "resultType": "complete", "content": [{ "type": "text", "text": text }] } })),
            Some(Fault::Dropped) => return,
            Some(Fault::Lost) => {
                act();
                return;
            }
            Some(Fault::Mute) => {
                act();
                std::thread::sleep(Duration::from_secs(3));
                return;
            }
            Some(Fault::Stuck) => {
                std::thread::sleep(Duration::from_secs(3));
                return;
            }
            Some(Fault::Later(ms)) => {
                drop(c);
                std::thread::sleep(Duration::from_millis(ms));
                act();
                return;
            }
            Some(Fault::Vague) => {
                act();
                (200, json!({ "id": 1, "jsonrpc": "2.0", "result": { "resultType": "complete", "content": [] } }))
            }
        };
        let events = status == 200 && line.contains("/mcp/") && world.lock().unwrap().events;
        let text = match &answer {
            Value::Null => String::new(),
            a if events => format!(": hello\n\nevent: message\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\n\nevent: message\ndata: {a}\n"),
            a => a.to_string(),
        };
        let kind = if events { "text/event-stream" } else { "application/json; charset=UTF-8" };
        if c.write_all(format!("HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\r\n{text}", text.len()).as_bytes()).is_err() {
            return;
        }
    }
}

fn refuse(status: u16, reason: &str) -> (u16, Value) {
    let error = json!({ "code": status, "details": [{ "reason": reason }], "message": "quotes test.account@example.com" });
    (status, json!({ "id": 1, "jsonrpc": "2.0", "result": { "isError": true, "resultType": "complete", "content": [{ "type": "text", "text": "quotes test.account@example.com" }], "_meta": { "google.com/error": error } } }))
}

fn done(v: Value) -> (u16, Value) {
    (200, json!({ "id": 1, "jsonrpc": "2.0", "result": { "resultType": "complete", "content": [{ "type": "text", "text": v.to_string() }], "structuredContent": v } }))
}

impl World {
    fn act(&mut self, line: &str, head: &str, body: &[u8]) -> (u16, Value) {
        let mut words = line.split(' ');
        let (method, path) = (words.next().unwrap(), words.next().unwrap());
        let header = |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|h| h.0.eq_ignore_ascii_case(name))).map_or("", |h| h.1);
        assert_eq!(method, "POST");
        if path == "/token" || path == "/revoke" {
            assert_eq!(header("content-type"), "application/x-www-form-urlencoded");
            let form = Url::parse(&format!("http://x/?{}", String::from_utf8(body.to_vec()).unwrap())).unwrap().query_pairs().into_owned().collect();
            return self.tokens(path, &form);
        }
        // What Google's real server refused on 30 December 2026 when it was missing.
        assert_eq!((header("content-type"), header("accept")), ("application/json", "application/json, text/event-stream"));
        assert_eq!((header("mcp-protocol-version"), header("mcp-method")), ("2026-07-28", "tools/call"));
        let call: Value = serde_json::from_slice(body).unwrap();
        let p = &call["params"];
        assert_eq!((call["jsonrpc"].as_str(), call["method"].as_str(), p["name"].as_str()), (Some("2.0"), Some("tools/call"), Some(header("mcp-name"))));
        assert!(p["_meta"]["io.modelcontextprotocol/clientCapabilities"]["elicitation"]["form"].is_object());
        if !header("authorization").strip_prefix("Bearer ").is_some_and(|t| self.tokens.iter().any(|k| k == t)) {
            return refuse(401, "");
        }
        let has = |s: &str| self.scope.split(' ').any(|w| w.ends_with(s));
        match (path, header("mcp-name")) {
            ("/people/mcp/v1", "search_contacts") if has("/contacts.readonly") => self.search(&p["arguments"]),
            ("/gmail/mcp/v1", "create_draft") if has("/gmail.drafts.create") => {
                self.drafts.push(p["arguments"].clone());
                done(json!({ "id": "r-1", "threadId": "t1", "viewUrl": "https://mail.google.com/" }))
            }
            ("/gmail/mcp/v1", "send_message") if has("/gmail.send") => self.send(p),
            _ => refuse(403, "ACCESS_TOKEN_SCOPE_INSUFFICIENT"),
        }
    }

    /// Emails to the account itself go out at once; for anybody else the person is asked first.
    fn send(&mut self, p: &Value) -> (u16, Value) {
        let form = &p["arguments"];
        let to: Vec<String> = ["to", "cc"].iter().flat_map(|l| form[l].as_array().unwrap()).map(|a| a.as_str().unwrap().to_string()).collect();
        let own = |a: &str| a.split_once('@').is_some_and(|(who, at)| format!("{}@{at}", who.split('+').next().unwrap()) == ME);
        if !to.iter().all(|a| own(a) || self.allowed.contains(a)) {
            let note = p["requestState"].as_str().unwrap_or_default();
            let answer = &p["inputResponses"]["approval_choice"];
            // An answer counts once, and only for exactly the email it was given for.
            if self.open.get(note) != Some(form) || answer["action"] != "accept" {
                let note = format!("{{\"elicitationId\":\"{}\"}}", self.open.len());
                self.open.insert(note.clone(), form.clone());
                return (200, question(&note));
            }
            self.open.remove(note);
            match answer["content"]["approval_choice"].as_str().unwrap() {
                "ALLOW_AUDIENCE_ALWAYS" => self.allowed.extend(to),
                "ALLOW_ONCE" => {}
                _ => return (200, json!({ "id": 1, "jsonrpc": "2.0", "result": { "isError": true, "resultType": "complete", "content": [{ "type": "text", "text": "Action canceled. The user declined the confirmation request." }] } })),
            }
        }
        self.sent.push(form.clone());
        done(json!({ "id": "m1", "threadId": "t1" }))
    }

    fn tokens(&mut self, path: &str, f: &HashMap<String, String>) -> (u16, Value) {
        let bad = |word: &str| (400, json!({ "error": word, "error_description": "quotes the invented-pass" }));
        if path == "/revoke" {
            if self.pass.is_none() || self.pass != f.get("token").cloned() {
                return bad("invalid_token");
            }
            self.pass = None;
            self.tokens.clear();
            return (200, Value::Null);
        }
        if (f["client_id"].as_str(), f["client_secret"].as_str()) != (ID, SECRET) {
            return (401, json!({ "error": "invalid_client" }));
        }
        self.made += 1;
        let mut answer = json!({ "access_token": format!("invented-token-{}", self.made), "expires_in": self.lasts, "token_type": "Bearer", "scope": self.scope });
        let claims = json!({ "iss": "https://accounts.google.com", "aud": ID, "email": ME }).to_string();
        answer["id_token"] = json!(format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode(claims)));
        if f["grant_type"] == "authorization_code" {
            let proof = URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, f["code_verifier"].as_bytes()));
            if self.codes.remove(&f["code"]) != Some((proof, f["redirect_uri"].clone())) {
                return bad("invalid_grant");
            }
            self.pass = Some(format!("1//invented-pass-{}", self.made));
            answer["refresh_token"] = json!(self.pass);
        } else if self.pass.is_none() || self.pass != f.get("refresh_token").cloned() {
            return bad("invalid_grant");
        }
        self.tokens.push(format!("invented-token-{}", self.made));
        (200, answer)
    }

    /// Finds the beginnings of words.
    fn search(&mut self, q: &Value) -> (u16, Value) {
        assert_eq!(q["maxResults"], 30);
        if self.asleep > 0 {
            self.asleep -= 1;
            return done(json!({}));
        }
        let asked = q["query"].as_str().unwrap().to_lowercase();
        let starts = |t: &str| t.to_lowercase().match_indices(&asked).any(|(i, _)| i == 0 || !t.to_lowercase().as_bytes()[i - 1].is_ascii_alphanumeric());
        let hit = |v: &&Value| v.as_object().unwrap().values().filter_map(|v| v.as_str()).any(starts);
        let found: Vec<_> = self.contacts.iter().filter(hit).take(30).map(|c| json!({ "name": c["name"], "email": c["email"] })).collect();
        done(if found.is_empty() { json!({}) } else { json!({ "results": found }) })
    }
}

/// Google's question before an email to somebody else, as in its guide.
pub fn question(note: &str) -> Value {
    let choice = json!({
        "type": "string",
        "title": "Allow EsyPilot to use send_message for these recipients?",
        "enum": ["ALLOW_ONCE", "ALLOW_AUDIENCE_ALWAYS", "ALLOW_TOOL_ALWAYS", "DENY_ONCE"],
        "enumNames": ["Allow once", "Always allow for these recipients", "Always allow this tool", "Don't allow"],
    });
    let form = json!({ "type": "object", "required": ["approval_choice"], "properties": { "approval_choice": choice } });
    let ask = json!({ "approval_choice": { "method": "elicitation/create", "params": { "mode": "form", "message": "**Send email**", "requestedSchema": form } } });
    json!({ "id": 1, "jsonrpc": "2.0", "result": { "resultType": "input_required", "inputRequests": ask, "requestState": note } })
}
