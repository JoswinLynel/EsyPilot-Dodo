//! Cloud AI providers behind one interface (docs/architecture/model-gateway.md, decisions D-036 to D-041). It knows
//! nothing about `automation`: the agent loop joins the two in Milestone 4.
mod anthropic;
pub mod check;
mod gemini;
pub(crate) mod http;
pub mod keys;
pub mod record;

use http::Http;
use keys::Secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::task::Poll;
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Providers with an adapter. One is offered in the app only when there is a key to test it with (D-040).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Service {
    #[allow(dead_code)] // built before the owner chose Gemini first; not offered
    Anthropic,
    Gemini,
}

impl Service {
    pub fn id(self) -> &'static str {
        match self {
            Service::Anthropic => "anthropic",
            Service::Gemini => "gemini",
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Service::Anthropic => "https://api.anthropic.com",
            Service::Gemini => "https://generativelanguage.googleapis.com",
        }
    }
}

pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments.
    pub schema: Value,
}

pub struct ToolResult {
    pub call_id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
}

enum Turn {
    Person(String),
    /// The provider's own reply blocks, sealed reasoning included, sent back exactly as they came.
    Model(Vec<Value>),
    Results(Vec<ToolResult>),
}

/// One conversation with one model. It can only be added to: newer models reject a conversation whose earlier part
/// changed, and an unchanged start is what providers can cache. Another model means another conversation.
pub struct Conversation {
    service: Service,
    model: String,
    system: String,
    tools: Vec<Tool>,
    turns: Vec<Turn>,
    /// How much the model reasons before it answers, in the provider's own words. None: the provider's default.
    pub effort: Option<&'static str>,
}

impl Conversation {
    pub fn new(service: Service, model: &str, system: &str, tools: Vec<Tool>) -> Self {
        Conversation { service, model: model.into(), system: system.into(), tools, turns: Vec::new(), effort: None }
    }

    pub fn person(&mut self, text: &str) {
        self.turns.push(Turn::Person(text.into()));
    }

    pub fn reply(&mut self, reply: &Reply) {
        // Providers refuse an empty turn, and a model may answer a tool result with nothing at all.
        if !reply.sealed.is_empty() {
            self.turns.push(Turn::Model(reply.sealed.clone()));
        }
    }

    pub fn results(&mut self, results: Vec<ToolResult>) {
        self.turns.push(Turn::Results(results));
    }
}

/// What the person can be shown while a reply arrives. Tool calls are not here: they come with the finished `Reply`
/// only (D-038).
#[derive(Debug, PartialEq)]
pub enum Event {
    Text(String),
    /// The reply so far is thrown away and asked for again.
    Restarted,
}

#[derive(Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// `Err` holds what the model wrote when it is not a JSON object: never run, returned to the model as an error.
    pub args: Result<Value, String>,
}

/// Tokens. `input` counts everything sent, the cached part included.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// Hears what each request used, with the model's id. All zero: a reply had begun, so it may be charged, but it ended
/// before the provider said how much.
type Used = Box<dyn Fn(&str, Usage) + Send + Sync>;

/// One request's tokens, reported when dropped, so that no way out skips them: an error, another try, a stop. `None`
/// while nothing has arrived: Google charges neither for errors nor for a request stopped before its first piece
/// (aistudio.google.com/docs/billing, 25 December 2026).
struct Bill<'a> {
    used: &'a Used,
    model: &'a str,
    tokens: Option<Usage>,
}

impl Drop for Bill<'_> {
    fn drop(&mut self) {
        if let Some(u) = self.tokens {
            (self.used)(self.model, u);
        }
    }
}

/// A whole reply that ended properly.
#[derive(Debug)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub usage: Usage,
    sealed: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub context: Option<u64>,
    pub max_output: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Key,
    /// The key is known, but its account or project may not be used: billing, verification, or a restriction.
    Account,
    NoCredit,
    /// A daily or monthly limit, which waiting a moment does not lift.
    Limit,
    Busy,
    Network,
    Silent,
    ModelUnavailable,
    TooLong,
    CutShort,
    Declined,
    Rejected,
    Unexpected,
    Stopped,
}

/// `detail` is for the log: a status, the provider's error type and its request number. Never the provider's message,
/// which can quote the key or the conversation.
#[derive(Debug)]
pub struct Error {
    pub kind: Kind,
    pub detail: String,
    /// How long the provider asked to wait.
    after: Option<Duration>,
    /// The provider said whether trying again makes sense.
    retry: Option<bool>,
    /// The status and the service's own word for the error, when it answered at all.
    pub said: Option<(u16, String)>,
}

impl Error {
    pub fn new(kind: Kind, detail: impl Into<String>) -> Self {
        Error { kind, detail: detail.into(), after: None, retry: None, said: None }
    }

    fn worth_retrying(&self) -> bool {
        matches!(self.kind, Kind::Busy | Kind::Network | Kind::Silent)
            && self.retry != Some(false)
            && self.after.is_none_or(|a| a <= LONGEST_WAIT)
    }
}

impl std::fmt::Display for Error {
    /// What the person reads.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self.kind {
            Kind::Key => "The provider did not accept this key. Check that it is complete and still active.",
            Kind::Account => "The provider refused this account or project. Check its billing and its restrictions.",
            Kind::Limit => "The account has reached its usage limit with the provider for now.",
            Kind::NoCredit => "The provider account has no credit left, or has reached its spending limit.",
            Kind::Busy => "The provider is busy. Try again in a moment.",
            Kind::Network => "EsyPilot could not reach the provider. Check the internet connection.",
            Kind::Silent => "The provider stopped answering.",
            Kind::ModelUnavailable => "This model is not available to your account. Choose another one.",
            Kind::TooLong => "The conversation is too long for this model. Start a new one.",
            Kind::CutShort => "The reply reached its length limit before it was finished.",
            Kind::Declined => "The model declined this request.",
            Kind::Rejected => "The provider did not accept the request. The log has its request number.",
            Kind::Unexpected => "The provider answered in a way EsyPilot does not understand.",
            Kind::Stopped => "Stopped.",
        })
    }
}

const RETRIES: u32 = 2;
/// A provider that asks for a longer wait gets no silent wait: the person is told it is busy.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

pub struct Provider {
    service: Service,
    http: Http,
    key: Secret,
    used: Used,
}

impl Provider {
    /// `address` is the one the key was saved for (`keys::load` checks that).
    pub fn new(service: Service, address: &str, key: Secret, used: impl Fn(&str, Usage) + Send + Sync + 'static) -> Result<Self, Error> {
        Ok(Provider { service, http: Http::new(address, http::LIMITS)?, key, used: Box::new(used) })
    }

    /// Gives the key back once it has been checked, to save it.
    pub fn into_key(self) -> Secret {
        self.key
    }

    /// The account's models. Uses no tokens, so it is also how a new key is checked.
    pub async fn models(&self, stop: watch::Receiver<bool>) -> Result<Vec<Model>, Error> {
        or_stopped(stop, async {
            match self.service {
                Service::Anthropic => anthropic::models(&self.http, &self.key).await,
                Service::Gemini => gemini::models(&self.http, &self.key).await,
            }
        })
        .await
    }

    /// Sends the conversation and waits for the whole reply. `stop` closes the connection at once; no event follows it.
    pub async fn send(&self, c: &Conversation, max_output: u32, mut on: impl FnMut(Event), stop: watch::Receiver<bool>) -> Result<Reply, Error> {
        if c.service != self.service {
            return Err(Error::new(Kind::Unexpected, "conversation belongs to another provider")); // never sent (D-036)
        }
        let start = Instant::now();
        let mut tries = 0;
        let result = or_stopped(stop, async {
            loop {
                let result = {
                    let mut bill = Bill { used: &self.used, model: &c.model, tokens: None };
                    match self.service {
                        Service::Anthropic => anthropic::send(&self.http, &self.key, c, max_output, &mut on, &mut bill.tokens).await,
                        Service::Gemini => gemini::send(&self.http, &self.key, c, max_output, &mut on, &mut bill.tokens).await,
                    }
                };
                match result {
                    Err(e) if tries < RETRIES && e.worth_retrying() => {
                        let wait = e.after.unwrap_or(self.http.backoff * 4u32.pow(tries));
                        tries += 1;
                        warn!("{} {}: {:?} ({}), trying again in {} ms", c.service.id(), c.model, e.kind, e.detail, wait.as_millis());
                        on(Event::Restarted);
                        tokio::time::sleep(wait).await;
                    }
                    r => return r,
                }
            }
        })
        .await;
        let ms = start.elapsed().as_millis();
        match &result {
            Ok(r) => info!("{} {}: {ms} ms, {} tries, tokens {:?}, {} tool calls", c.service.id(), c.model, tries + 1, r.usage, r.calls.len()),
            Err(e) => warn!("{} {}: {:?} ({}) after {ms} ms", c.service.id(), c.model, e.kind, e.detail),
        }
        result
    }
}

/// Whether an address is a server on this PC, as tests use.
pub fn is_this_pc(address: &str) -> bool {
    http::allowed(address) == Some(true)
}

async fn or_stopped<T>(stop: watch::Receiver<bool>, work: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
    unless_stopped(stop, work).await.unwrap_or_else(|| Err(Error::new(Kind::Stopped, "stopped")))
}

/// Runs `work` until it ends or `stop` turns true, whichever is first; the loser is dropped, which closes its
/// connection. If whoever holds the other end of `stop` is gone, that counts as stop.
pub(crate) async fn unless_stopped<T>(mut stop: watch::Receiver<bool>, work: impl Future<Output = T>) -> Option<T> {
    let mut stopped = pin!(async move {
        let _ = stop.wait_for(|s| *s).await;
    });
    let mut work = pin!(work);
    poll_fn(|cx| {
        if stopped.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        work.as_mut().poll(cx).map(Some)
    })
    .await
}

#[cfg(test)]
pub mod tests;
