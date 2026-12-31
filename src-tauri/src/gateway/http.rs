//! The HTTPS connection every adapter shares: where a key may be sent, time limits, server-sent events, and turning
//! failures into one set of errors.
use super::{Error, Kind};
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{Client, Method, Response, Url};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Limits {
    pub connect: Duration,
    /// Not one byte for this long. Gemini sends nothing at all until it has finished reasoning: 7.6 s for 960 tokens on
    /// 3.8 Flash (25 December 2026). Too short a limit would cut long reasoning off and pay for it again.
    pub silence: Duration,
}

pub const LIMITS: Limits = Limits { connect: Duration::from_secs(10), silence: Duration::from_secs(180) };

const MAX_ERROR: usize = 64 * 1024;
const MAX_JSON: usize = 8 * 1024 * 1024;
const MAX_EVENT: usize = 16 * 1024 * 1024;

pub struct Http {
    client: Client,
    address: String,
    /// The first wait before trying again, when the provider does not name one; the next is four times as long.
    pub backoff: Duration,
    /// Set only by the recording mode (`record`).
    pub tap: Option<Tap>,
}

/// Every piece of reply body as it arrived, and when.
pub type Tap = Arc<Mutex<Vec<(Instant, Vec<u8>)>>>;

/// Reads an adapter's error body: what kind it is, if the provider's own words for it say so, and those words.
pub type ReadError = fn(&Value) -> (Option<Kind>, String);

impl Http {
    pub fn new(address: &str, limits: Limits) -> Result<Self, Error> {
        let local = allowed(address).ok_or_else(|| Error::new(Kind::Rejected, "address is neither https nor this PC"))?;
        let _ = rustls::crypto::ring::default_provider().install_default(); // only the first call counts
        let mut b = Client::builder()
            .redirect(reqwest::redirect::Policy::none()) // a key is never led elsewhere
            .connect_timeout(limits.connect)
            .read_timeout(limits.silence)
            .pool_idle_timeout(Duration::from_secs(60))
            .tcp_keepalive(Duration::from_secs(30));
        if local {
            b = b.no_proxy(); // plain http to this PC must not leave it through a proxy
        }
        let client = b.build().map_err(|_| Error::new(Kind::Network, "client could not be made"))?;
        Ok(Http { client, address: address.trim_end_matches('/').into(), backoff: Duration::from_secs(1), tap: None })
    }

    pub async fn get(&self, path: &str, headers: HeaderMap, read: ReadError) -> Result<Value, Error> {
        let response = self.client.get(format!("{}{path}", self.address)).headers(headers).send().await.map_err(lost)?;
        let mut b = check(self.body(response), read).await?;
        let body = b.read_up_to(MAX_JSON).await?;
        serde_json::from_slice(&body).map_err(|_| Error::new(Kind::Unexpected, "reply is not JSON"))
    }

    /// The same connection to another address of the same service.
    pub fn at(&self, address: &str) -> Result<Self, Error> {
        if allowed(address).is_none() || allowed(address) != allowed(&self.address) {
            return Err(Error::new(Kind::Rejected, "address is not like the first one"));
        }
        Ok(Http { client: self.client.clone(), address: address.trim_end_matches('/').into(), backoff: self.backoff, tap: None })
    }

    /// One request with a JSON answer; an empty answer is `Null`. It is never repeated here: what a lost answer means
    /// is for the caller to find out.
    pub async fn call(&self, method: Method, path: &str, headers: HeaderMap, body: Vec<u8>, within: Duration, read: ReadError) -> Result<Value, Error> {
        let r = self.client.request(method, format!("{}{path}", self.address)).headers(headers).timeout(within).body(body);
        let mut b = check(self.body(r.send().await.map_err(lost)?), read).await?;
        let events = b.response.headers().get("content-type").is_some_and(|t| t.as_bytes().starts_with(b"text/event-stream"));
        let body = b.read_up_to(MAX_JSON).await?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        if events {
            return answer(body).ok_or_else(|| Error::new(Kind::Unexpected, "no answer among the events"));
        }
        serde_json::from_slice(&body).map_err(|_| Error::new(Kind::Unexpected, "reply is not JSON"))
    }

    pub async fn stream(&self, path: &str, headers: HeaderMap, body: &Value, read: ReadError) -> Result<Events, Error> {
        let response = self
            .client
            .post(format!("{}{path}", self.address))
            .headers(headers)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(lost)?;
        Ok(Events { body: check(self.body(response), read).await?, lines: Lines::default() })
    }

    fn body(&self, response: Response) -> Body {
        Body { response, tap: self.tap.clone() }
    }
}

/// The answer in a JSON-RPC reply that came as events. Others, such as notes on the progress, have no `id`.
fn answer(mut body: Vec<u8>) -> Option<Value> {
    body.extend(b"\n\n");
    let mut lines = Lines { buffer: body, ..Lines::default() };
    std::iter::from_fn(|| lines.event()).filter_map(|e| serde_json::from_str::<Value>(&e).ok()).find(|v| !v["id"].is_null())
}

/// Whether a key may be sent to this address, and if so whether it is this PC: https anywhere, plain http only here.
pub fn allowed(address: &str) -> Option<bool> {
    let u = Url::parse(address).ok()?;
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
        return None;
    }
    let local = matches!(u.host_str()?, "127.0.0.1" | "localhost" | "[::1]");
    (u.scheme() == "https" || (u.scheme() == "http" && local)).then_some(local)
}

/// A header holding a key, marked so that no library prints it.
pub fn secret_header(value: &str) -> Result<HeaderValue, Error> {
    let mut v = HeaderValue::from_str(value).map_err(|_| Error::new(Kind::Key, "key cannot be sent"))?;
    v.set_sensitive(true);
    Ok(v)
}

/// The detail of an error where nothing has left this PC yet.
pub const UNREACHED: &str = "could not connect";

fn lost(e: reqwest::Error) -> Error {
    if e.is_connect() {
        Error::new(Kind::Network, UNREACHED)
    } else if e.is_timeout() {
        Error::new(Kind::Silent, "no answer in time")
    } else {
        Error::new(Kind::Network, "connection lost")
    }
}

struct Body {
    response: Response,
    tap: Option<Tap>,
}

impl Body {
    async fn chunk(&mut self) -> Result<Option<impl std::ops::Deref<Target = [u8]>>, Error> {
        let c = self.response.chunk().await.map_err(lost)?;
        if let (Some(tap), Some(c)) = (&self.tap, &c) {
            tap.lock().unwrap().push((Instant::now(), c.to_vec()));
        }
        Ok(c)
    }

    async fn read_up_to(&mut self, max: usize) -> Result<Vec<u8>, Error> {
        let mut body = Vec::new();
        while let Some(c) = self.chunk().await? {
            if body.len() + c.len() > max {
                return Err(Error::new(Kind::Unexpected, "reply is too large"));
            }
            body.extend_from_slice(&c);
        }
        Ok(body)
    }
}

/// Passes a success on; turns anything else into an error.
async fn check(mut b: Body, read: ReadError) -> Result<Body, Error> {
    let r = &b.response;
    let status = r.status().as_u16();
    if r.status().is_success() {
        return Ok(b);
    }
    let header = |name: &str| r.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let id = header("request-id").or_else(|| header("x-request-id")).unwrap_or_default();
    let after = header("retry-after").and_then(|v| v.trim().parse().ok()).map(Duration::from_secs);
    let retry = header("x-should-retry").and_then(|v| v.parse().ok());
    let body = b.read_up_to(MAX_ERROR).await.unwrap_or_default();
    let (kind, words) = serde_json::from_slice(&body).map(|v| read(&v)).unwrap_or_default();
    let kind = kind.unwrap_or(match status {
        401 => Kind::Key,
        402 => Kind::NoCredit,
        403 | 404 => Kind::ModelUnavailable,
        413 => Kind::TooLong,
        408 | 409 | 429 | 500.. => Kind::Busy,
        300..=399 => Kind::Unexpected,
        _ => Kind::Rejected,
    });
    Err(Error { kind, detail: format!("{status} {} {}", word(&words), word(&id)), after, retry, said: Some((status, word(&words))) })
}

/// Only what an error type or a request number is made of reaches the log, whatever the provider sends.
pub fn word(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ')).take(80).collect()
}

/// A reply arriving as server-sent events.
pub struct Events {
    body: Body,
    lines: Lines,
}

impl Events {
    /// The next event's data, or `None` when the connection has closed. An event cut off by the close is dropped.
    pub async fn next(&mut self) -> Result<Option<String>, Error> {
        loop {
            if let Some(data) = self.lines.event() {
                return Ok(Some(data));
            }
            if self.lines.buffer.len() + self.lines.data.len() > MAX_EVENT {
                return Err(Error::new(Kind::Unexpected, "event is too large"));
            }
            match self.body.chunk().await? {
                Some(c) => self.lines.buffer.extend_from_slice(&c),
                None => return Ok(None),
            }
        }
    }
}

/// The event stream format, fed in pieces that may be cut anywhere, inside a character or a line break included.
/// Event names are not needed: every provider repeats the type in the data.
#[derive(Default)]
pub struct Lines {
    pub buffer: Vec<u8>,
    /// Up to here the buffer holds no line break.
    seen: usize,
    data: String,
    any: bool,
}

impl Lines {
    pub fn event(&mut self) -> Option<String> {
        while let Some(i) = self.buffer[self.seen..].iter().position(|b| *b == b'\n').map(|i| i + self.seen) {
            let mut line: Vec<u8> = self.buffer.drain(..=i).collect();
            self.seen = 0;
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.is_empty() {
                if std::mem::take(&mut self.any) {
                    return Some(std::mem::take(&mut self.data));
                }
            } else if let Some(d) = line.strip_prefix(b"data:") {
                if self.any {
                    self.data.push('\n');
                }
                self.any = true;
                self.data.push_str(&String::from_utf8_lossy(d.strip_prefix(b" ").unwrap_or(d)));
            }
        }
        self.seen = self.buffer.len();
        None
    }
}
