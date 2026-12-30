//! A stand-in for Google on this PC: sign-in, Gmail drafts and contacts, as Google's pages describe them. It keeps
//! everything it receives and fails when told to. It shows that EsyPilot keeps its side; only step 3 shows Google's.
use super::Google;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use reqwest::Url;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const ID: &str = "123-invented.apps.googleusercontent.com";
pub const SECRET: &str = "invented-secret-code";
pub const ME: &str = "test.account@example.com";
pub const ALL: &str = "https://www.googleapis.com/auth/gmail.compose https://www.googleapis.com/auth/contacts.readonly https://www.googleapis.com/auth/contacts.other.readonly";

#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// Refuses with this status and reason; nothing is done.
    Status(u16, &'static str),
    /// Closes the connection without doing anything.
    Dropped,
    /// Does it, then closes the connection without an answer.
    Lost,
    /// Does it, but never answers.
    Mute,
    /// Closes the connection at once and does it this many milliseconds later.
    Later(u64),
    /// Does it and answers without saying that it was sent.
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
    pub drafts: BTreeMap<String, Vec<u8>>,
    pub sent: Vec<Vec<u8>>,
    pub contacts: Vec<Value>,
    pub others: Vec<Value>,
    warm: Vec<String>,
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

pub fn person(name: &str, addresses: &[&str]) -> Value {
    json!({ "person": { "resourceName": "people/c1", "names": [{ "displayName": name }], "emailAddresses": addresses.iter().map(|a| json!({ "value": a })).collect::<Vec<_>>() } })
}

impl Standin {
    pub fn new() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let at = format!("http://127.0.0.1:{port}");
        let google = Google { signin: format!("{at}/o/oauth2/v2/auth"), tokens: at.clone(), mail: at.clone(), people: at, slot: format!("google-{port}"), patience: Duration::from_millis(600), settle: Duration::from_millis(150) };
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
        let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string();
        let fault = {
            let mut w = world.lock().unwrap();
            w.seen.push((line.clone(), body.clone()));
            let i = w.faults.iter().position(|f| line.contains(f.0));
            i.and_then(|i| w.faults.remove(i)).map(|f| f.1)
        };
        let act = || world.lock().unwrap().act(&line, &head, &body);
        let (status, answer) = match fault {
            None => act(),
            Some(Fault::Status(s, reason)) => (s, json!({ "error": { "code": s, "errors": [{ "reason": reason, "message": "quotes test.account@example.com" }] } })),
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
            Some(Fault::Later(ms)) => {
                drop(c);
                std::thread::sleep(Duration::from_millis(ms));
                act();
                return;
            }
            Some(Fault::Vague) => {
                act();
                (200, json!({ "id": "m1" }))
            }
        };
        let text = if answer.is_null() { String::new() } else { answer.to_string() };
        if c.write_all(format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{text}", text.len()).as_bytes()).is_err() {
            return;
        }
    }
}

fn refuse(status: u16, reason: &str) -> (u16, Value) {
    (status, json!({ "error": { "code": status, "errors": [{ "reason": reason }] } }))
}

impl World {
    fn act(&mut self, line: &str, head: &str, body: &[u8]) -> (u16, Value) {
        let (method, target) = line.split_once(' ').unwrap();
        let url = Url::parse("http://x").unwrap().join(target).unwrap();
        let (path, query) = (url.path(), url.query_pairs().into_owned().collect::<HashMap<_, _>>());
        let kind = head.lines().find_map(|l| l.to_lowercase().starts_with("content-type: ").then(|| l[14..].to_string())).unwrap_or_default();
        if path == "/token" || path == "/revoke" {
            assert_eq!(kind, "application/x-www-form-urlencoded");
            let form = Url::parse(&format!("http://x/?{}", String::from_utf8(body.to_vec()).unwrap())).unwrap().query_pairs().into_owned().collect();
            return self.tokens(path, &form);
        }
        let pass = head.lines().find_map(|l| l.to_lowercase().starts_with("authorization: bearer ").then(|| l[22..].to_string()));
        if !pass.is_some_and(|p| self.tokens.contains(&p)) {
            return refuse(401, "authError");
        }
        let has = |s: &str| self.scope.split(' ').any(|w| w.ends_with(s));
        let id = path.rsplit('/').next().unwrap().to_string();
        match (method, path) {
            ("GET", "/v1/people:searchContacts") if has("/contacts.readonly") => self.search(path, &query, true),
            ("GET", "/v1/otherContacts:search") if has("/contacts.other.readonly") => self.search(path, &query, false),
            _ if !has("/gmail.compose") => refuse(403, "insufficientPermissions"),
            ("GET", "/gmail/v1/users/me/profile") => (200, json!({ "emailAddress": ME, "messagesTotal": 3 })),
            ("POST", "/upload/gmail/v1/users/me/drafts") => {
                assert_eq!((kind.as_str(), query["uploadType"].as_str()), ("message/rfc822", "media"));
                self.made += 1;
                let id = format!("r-{}", self.made);
                self.drafts.insert(id.clone(), body.to_vec());
                (200, json!({ "id": id, "message": { "id": "m0", "labelIds": ["DRAFT"] } }))
            }
            ("PUT", p) if p.starts_with("/upload/gmail/v1/users/me/drafts/") && self.drafts.contains_key(&id) => {
                assert_eq!((kind.as_str(), query["uploadType"].as_str()), ("message/rfc822", "media"));
                self.drafts.insert(id.clone(), body.to_vec());
                (200, json!({ "id": id, "message": { "id": "m0", "labelIds": ["DRAFT"] } }))
            }
            ("POST", "/upload/gmail/v1/users/me/drafts/send") => {
                assert_eq!(query["uploadType"], "multipart");
                let line = kind.strip_prefix("multipart/related; boundary=").unwrap();
                let parts = split(body, line);
                assert_eq!(parts.len(), 2);
                let (about, meta) = halves(&parts[0]);
                assert!(about.contains("application/json"));
                let id = serde_json::from_slice::<Value>(meta).unwrap()["id"].as_str().unwrap().to_string();
                let (about, mail) = halves(&parts[1]);
                assert_eq!(about, "Content-Type: message/rfc822");
                if self.drafts.remove(&id).is_none() {
                    return refuse(404, "notFound");
                }
                self.sent.push(mail.to_vec());
                (200, json!({ "id": "m1", "threadId": "t1", "labelIds": ["SENT"] }))
            }
            ("GET", p) if p.starts_with("/gmail/v1/users/me/drafts/") => match self.drafts.get(&id) {
                Some(raw) => (200, json!({ "id": id, "message": { "id": "m0", "labelIds": ["DRAFT"], "payload": payload(raw) } })),
                None => refuse(404, "notFound"),
            },
            _ => refuse(404, "notFound"),
        }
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

    /// Finds the beginnings of words, but only once the list has been asked for with nothing to look for.
    fn search(&mut self, path: &str, q: &HashMap<String, String>, saved: bool) -> (u16, Value) {
        assert!(q["readMask"].contains("emailAddresses"));
        if q["query"].is_empty() {
            self.warm.push(path.into());
            return (200, json!({}));
        }
        assert!(self.warm.iter().any(|w| w == path), "searched before the first, empty search");
        if self.asleep > 0 {
            self.asleep -= 1;
            return (200, json!({}));
        }
        let asked = q["query"].to_lowercase();
        let all = if saved { &self.contacts } else { &self.others };
        let hit = |v: &&Value| v["person"].as_object().unwrap().values().filter_map(|v| v.as_array()).flatten().flat_map(|v| v.as_object().unwrap().values()).filter_map(|v| v.as_str())
            .any(|t| t.to_lowercase().match_indices(&asked).any(|(i, _)| i == 0 || !t.to_lowercase().as_bytes()[i - 1].is_ascii_alphanumeric()));
        let found: Vec<_> = all.iter().filter(hit).take(30).cloned().collect();
        (200, if found.is_empty() { json!({}) } else { json!({ "results": found }) })
    }
}

/// The pieces between lines of `--mark`.
fn split(body: &[u8], mark: &str) -> Vec<Vec<u8>> {
    let mark = format!("--{mark}").into_bytes();
    let at: Vec<usize> = body.windows(mark.len()).enumerate().filter(|(_, w)| *w == mark).map(|(i, _)| i).collect();
    assert!(body[at[at.len() - 1] + mark.len()..].starts_with(b"--"), "the last piece is not closed");
    at.windows(2).map(|w| body[w[0] + mark.len() + 2..w[1] - 2].to_vec()).collect()
}

fn halves(piece: &[u8]) -> (String, &[u8]) {
    let i = piece.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    (String::from_utf8(piece[..i].to_vec()).unwrap(), &piece[i + 4..])
}

/// A message the way Gmail describes it with `format=full`.
pub fn payload(raw: &[u8]) -> Value {
    let (head, body) = halves(raw);
    assert!(head.is_ascii() && head.lines().all(|l| l.len() <= 998), "a header no mail program has to accept");
    let headers: Vec<(String, String)> = head.replace("\r\n ", " ").lines().map(|l| l.split_once(": ").unwrap()).map(|(n, v)| (n.into(), plain(v))).collect();
    let get = |n: &str| headers.iter().find(|h| h.0 == n).map_or("", |h| h.1.as_str());
    let kind = get("Content-Type").split(';').next().unwrap().to_string();
    let mut v = json!({ "mimeType": kind, "filename": filename(get("Content-Disposition")), "headers": headers.iter().map(|h| json!({ "name": h.0, "value": h.1 })).collect::<Vec<_>>() });
    if kind.starts_with("multipart/") {
        let mark = get("Content-Type").split("boundary=\"").nth(1).unwrap().trim_end_matches('"');
        v["parts"] = split(body, mark).iter().map(|p| payload(p)).collect();
    } else {
        let bytes = match get("Content-Transfer-Encoding") {
            "base64" => STANDARD.decode(body.iter().filter(|b| !b.is_ascii_whitespace()).copied().collect::<Vec<_>>()).unwrap(),
            _ => body.to_vec(),
        };
        v["body"] = if v["filename"] == "" { json!({ "size": bytes.len(), "data": URL_SAFE.encode(&bytes) }) } else { json!({ "size": bytes.len(), "attachmentId": "a1" }) };
    }
    v
}

fn plain(v: &str) -> String {
    let v = v.replace("?= =?", "?==?"); // the space between two encoded pieces does not count
    let mut out = String::new();
    let mut rest = v.as_str();
    while let Some((before, after)) = rest.split_once("=?UTF-8?B?") {
        let (word, after) = after.split_once("?=").unwrap();
        assert!(word.len() <= 63);
        out += before;
        out += std::str::from_utf8(&STANDARD.decode(word).unwrap()).unwrap();
        rest = after;
    }
    out + rest
}

fn filename(v: &str) -> String {
    let coded: String = v.split(';').skip(1).map(|p| p.trim().split_once('=').unwrap().1).collect();
    let Some(coded) = coded.strip_prefix("UTF-8''") else { return coded };
    let (mut out, b) = (Vec::new(), coded.as_bytes());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&coded[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}
