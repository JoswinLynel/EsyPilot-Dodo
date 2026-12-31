//! Signing in on Google's own page and keeping the pass it gives. EsyPilot never sees the password.
//! https://developers.google.com/identity/protocols/oauth2/native-app
use super::people::valid;
use super::{b64url, fail, random, read_error, Fail, Google, Problem};
use crate::gateway::http::{secret_header, Http, Limits};
use crate::gateway::keys::{self, Secret};
use crate::gateway::unless_stopped;
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use reqwest::{Method, Url};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::timeout;

/// No permission to read anything in the mailbox, drafts included.
const SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const DRAFTS: &str = "https://www.googleapis.com/auth/gmail.drafts.create";
const CONTACTS: &str = "https://www.googleapis.com/auth/contacts.readonly";

const TIME_TO_SIGN_IN: Duration = Duration::from_secs(300);

/// The two codes of the person's own registration at Google.
pub struct Client {
    id: Secret,
    secret: Secret,
}

impl Client {
    /// `None` if these cannot be the codes, for example when they are swapped.
    pub fn new(id: String, secret: String) -> Option<Self> {
        let c = Client { id: Secret::new(id)?, secret: Secret::new(secret)? };
        c.id.expose().ends_with(".apps.googleusercontent.com").then_some(c)
    }
}

/// Google's short pass, good for about an hour. Only in memory.
struct Token {
    value: Secret,
    until: Instant,
    /// The person allowed the saved contacts.
    contacts: bool,
}

pub struct Account {
    pub(super) google: Google,
    tokens: Http,
    pub(super) mail: Http,
    pub(super) people: Http,
    client: Client,
    pass: Secret,
    token: Mutex<Option<Token>>,
    /// The account's own address, as Google last named it.
    address: Mutex<Option<String>>,
    /// Somebody has been looked up since EsyPilot started.
    pub(super) warm: Mutex<bool>,
}

fn names(g: &Google) -> [String; 3] {
    ["id", "secret", "pass"].map(|n| format!("{}-{n}", g.slot))
}

/// Saves the two codes, so that signing in again does not need them. Google shows the secret only once.
fn save_client(g: &Google, c: &Client) -> Result<(), Problem> {
    let [id, secret, _] = names(g);
    keys::save(&id, &g.tokens, &c.id).and_then(|_| keys::save(&secret, &g.tokens, &c.secret)).map_err(storage)
}

fn forget_client(g: &Google) -> Result<(), Problem> {
    let [id, secret, _] = names(g);
    keys::remove(&id).and_then(|_| keys::remove(&secret)).map_err(storage)
}

pub fn load_client(g: &Google) -> Result<Option<Client>, Problem> {
    let [id, secret, _] = names(g);
    let get = |n| keys::load(n, &g.tokens).map_err(storage);
    Ok(get(&id)?.zip(get(&secret)?).map(|(id, secret)| Client { id, secret }))
}

/// The account signed in to earlier, if there is one. Asks Google nothing.
pub fn load(g: &Google) -> Result<Option<Account>, Problem> {
    let pass = keys::load(&names(g)[2], &g.tokens).map_err(storage)?;
    match load_client(g)?.zip(pass) {
        Some((client, pass)) => Account::new(g, client, pass).map(Some),
        None => Ok(None),
    }
}

fn storage(e: windows::core::Error) -> Problem {
    warn!("gmail: Windows Credential Manager failed ({})", e.code());
    Problem::Storage
}

/// Opens Google's page with `open` and waits for the person to finish there. The pass is saved before this returns; the
/// two codes are saved first and deleted again only if Google refuses them.
pub async fn sign_in(g: &Google, client: Client, open: impl FnOnce(&str) -> bool, stop: watch::Receiver<bool>) -> Result<Account, Problem> {
    save_client(g, &client)?;
    let result = go(g, client, open, stop).await;
    if let Err(Problem::Codes) = result {
        forget_client(g)?;
    }
    result
}

async fn go(g: &Google, client: Client, open: impl FnOnce(&str) -> bool, stop: watch::Receiver<bool>) -> Result<Account, Problem> {
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| Problem::Browser)?; // this PC only, a free port
    let back = format!("http://{}", listener.local_addr().map_err(|_| Problem::Browser)?);
    let (state, proof) = (random(), random());
    let challenge = b64url(ring::digest::digest(&ring::digest::SHA256, proof.as_bytes()).as_ref());
    let scope = ["openid", "email", SEND, DRAFTS, CONTACTS].join(" ");
    let page = Url::parse_with_params(&g.signin, [
        ("client_id", client.id.expose()),
        ("redirect_uri", &back),
        ("response_type", "code"),
        ("scope", &scope),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
    ]);
    if !page.is_ok_and(|p| open(p.as_str())) {
        return Err(Problem::Browser);
    }
    let waiting = timeout(TIME_TO_SIGN_IN, answer(&listener, &state));
    let code = unless_stopped(stop.clone(), waiting).await.ok_or(Problem::Stopped)?.map_err(|_| Problem::TooLate)??;
    drop(listener); // nobody else is listened to

    let account = Account::new(g, client, Secret::new("none".into()).ok_or(Problem::Unexpected)?)?;
    let fields = [("grant_type", "authorization_code"), ("code", &code), ("code_verifier", &proof), ("redirect_uri", &back)];
    // Not stopped halfway: a pass that Google has given must be kept or cancelled, not lost.
    let v = account.ask("/token", &fields).await?;
    let pass = v["refresh_token"].as_str().and_then(|p| Secret::new(p.into())).ok_or(Problem::Unexpected)?;
    let account = Account { pass, ..account };
    let kept = match account.keep(&v) {
        _ if *stop.borrow() => Err(Problem::Stopped),
        Ok(_) if account.address().is_none() => Err(Problem::Unexpected),
        Ok(_) => keys::save(&names(g)[2], &g.tokens, &account.pass).map_err(storage),
        Err(p) => Err(p),
    };
    if let Err(p) = kept {
        account.cancel().await;
        return Err(p);
    }
    info!("gmail: signed in");
    Ok(account)
}

/// Google's answer, brought by the person's browser. Anything else that knocks is turned away and the wait goes on.
async fn answer(listener: &TcpListener, state: &str) -> Result<String, Problem> {
    loop {
        let Ok((mut s, _)) = listener.accept().await else { continue };
        // Browsers also open connections they never use, so none of them may hold up the next for long.
        let Ok(Some(target)) = timeout(Duration::from_secs(2), target(&mut s)).await else { continue };
        let Some(u) = Url::parse("http://127.0.0.1").ok().and_then(|u| u.join(&target).ok()) else { continue };
        let get = |name: &str| u.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
        if u.path() != "/" || get("state").as_deref() != Some(state) {
            reply(&mut s, "404 Not Found", "There is nothing here.").await;
            continue;
        }
        let result = match (get("code"), get("error").as_deref()) {
            (Some(code), None) => Ok(code),
            (_, Some("access_denied")) => Err(Problem::Declined),
            (_, e) => {
                warn!("gmail: Google's page ended with {}", crate::gateway::http::word(e.unwrap_or("no answer")));
                Err(Problem::Rejected)
            }
        };
        reply(&mut s, "200 OK", "You can close this page. EsyPilot shows whether Gmail is connected.").await;
        return result;
    }
}

/// What a browser asks for: the second word of its first line, once the whole request has arrived.
async fn target(s: &mut TcpStream) -> Option<String> {
    let (mut got, mut buf) = (Vec::new(), [0u8; 2048]);
    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut buf).await.ok()?;
        if n == 0 || got.len() > 16 * 1024 {
            return None;
        }
        got.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8(got).ok()?;
    let mut words = text.lines().next()?.split(' ');
    (words.next() == Some("GET")).then(|| words.next().map(str::to_string)).flatten().filter(|t| t.starts_with('/') && !t.starts_with("//"))
}

async fn reply(s: &mut TcpStream, status: &str, words: &str) {
    let body = format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>EsyPilot</title><p>{words}</p></html>");
    let head = format!("HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\ncontent-security-policy: default-src 'none'\r\nconnection: close\r\n\r\n", body.len());
    let _ = timeout(Duration::from_secs(2), async {
        let _ = s.write_all((head + &body).as_bytes()).await;
        let _ = s.shutdown().await;
    })
    .await;
}

/// The address in Google's note on who signed in. It came straight from Google over https, so its signature adds nothing
/// (https://developers.google.com/identity/openid-connect/openid-connect#obtainuserinfo).
fn owner(v: &Value, client: &str) -> Option<String> {
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(v["id_token"].as_str()?.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    claims["email"].as_str().filter(|a| claims["aud"] == client && valid(a)).map(str::to_string)
}

impl Account {
    fn new(g: &Google, client: Client, pass: Secret) -> Result<Self, Problem> {
        // Each request has its own time limit; this one only has to be longer than the longest of them.
        let limits = Limits { connect: Duration::from_secs(10), silence: Duration::from_secs(900) };
        let unusable = |e| Problem::from(fail("address", e));
        let tokens = Http::new(&g.tokens, limits).map_err(unusable)?;
        let (mail, people) = (tokens.at(&g.mail).map_err(unusable)?, tokens.at(&g.people).map_err(unusable)?);
        Ok(Account { google: g.clone(), tokens, mail, people, client, pass, token: Mutex::default(), address: Mutex::default(), warm: Mutex::new(false) })
    }

    /// A request about the sign-in itself, with the two codes.
    async fn ask(&self, path: &str, fields: &[(&str, &str)]) -> Result<Value, Fail> {
        let codes = [("client_id", self.client.id.expose()), ("client_secret", self.client.secret.expose())];
        let form = Url::parse_with_params("http://form", fields.iter().chain(&codes)).ok().and_then(|u| u.query().map(str::to_string)).unwrap_or_default();
        let headers = HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static("application/x-www-form-urlencoded"))]);
        self.tokens.call(Method::POST, path, headers, form.into_bytes(), self.google.patience, read_error).await.map_err(|e| fail("sign-in", e))
    }

    /// Keeps the short pass from Google's reply, if it came with the permission to send and to make drafts.
    fn keep(&self, v: &Value) -> Result<(HeaderValue, bool), Problem> {
        let has = |s: &str| v["scope"].as_str().unwrap_or_default().split(' ').any(|w| w == s);
        if !has(SEND) || !has(DRAFTS) {
            return Err(Problem::NoPermission);
        }
        let value = v["access_token"].as_str().and_then(|t| Secret::new(t.into())).ok_or(Problem::Unexpected)?;
        let header = secret_header(&format!("Bearer {}", value.expose())).map_err(|_| Problem::Unexpected)?;
        let contacts = has(CONTACTS);
        let lasts = Duration::from_secs(v["expires_in"].as_u64().unwrap_or(0).min(86_400));
        if let Some(a) = owner(v, self.client.id.expose()) {
            *self.address.lock().unwrap() = Some(a);
        }
        *self.token.lock().unwrap() = Some(Token { value, until: Instant::now() + lasts, contacts });
        Ok((header, contacts))
    }

    /// A short pass that is good for another minute at least, asking Google for a new one if need be.
    pub(super) async fn token(&self) -> Result<(HeaderValue, bool), Fail> {
        let known = self.token.lock().unwrap().as_ref().filter(|t| t.until > Instant::now() + Duration::from_secs(60)).map(|t| (secret_header(&format!("Bearer {}", t.value.expose())), t.contacts));
        if let Some((Ok(header), contacts)) = known {
            return Ok((header, contacts));
        }
        let v = self.ask("/token", &[("grant_type", "refresh_token"), ("refresh_token", self.pass.expose())]).await;
        // Whatever was asked for next has not been sent.
        v.map_err(|f| Fail { refused: true, ..f }).and_then(|v| self.keep(&v).map_err(|problem| Fail { problem, refused: true }))
    }

    /// Forgets the short pass, for example because Google does not accept it any more.
    pub(super) fn stale(&self) {
        *self.token.lock().unwrap() = None;
    }

    /// Asks Google whether the sign-in is still good, and whether the contacts are allowed. Nothing in the account is
    /// looked at.
    pub async fn check(&self) -> Result<bool, Problem> {
        self.stale();
        Ok(self.token().await?.1)
    }

    /// The account's own address. `None` only after a restart, until Google has been asked for anything.
    pub fn address(&self) -> Option<String> {
        self.address.lock().unwrap().clone()
    }

    /// Tells Google to cancel the pass. One that Google does not know any more is as good as cancelled.
    pub async fn cancel(&self) -> bool {
        let body = Url::parse_with_params("http://form", [("token", self.pass.expose())]).ok().and_then(|u| u.query().map(str::to_string)).unwrap_or_default();
        let headers = HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static("application/x-www-form-urlencoded"))]);
        match self.tokens.call(Method::POST, "/revoke", headers, body.into_bytes(), self.google.patience, read_error).await {
            Ok(_) => true,
            Err(e) if e.said.as_ref().is_some_and(|s| s.1 == "invalid_token") => true,
            Err(e) => {
                fail("disconnect", e);
                false
            }
        }
    }

    /// Cancels the pass at Google and deletes it here, in any case. `false`: Google could not be told, so the person has
    /// to remove EsyPilot on Google's own page.
    pub async fn disconnect(&self) -> Result<bool, Problem> {
        let cancelled = self.cancel().await;
        keys::remove(&names(&self.google)[2]).map_err(storage)?;
        info!("gmail: disconnected, cancelled at Google: {cancelled}");
        Ok(cancelled)
    }
}
