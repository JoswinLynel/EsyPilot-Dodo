//! Gmail and Google's contacts (docs/milestones/m5-plan.md, D-064 to D-070). Nothing here decides whether an email may
//! go out: that is the person's click, asked for by the agent. This part makes sure that what goes out is what was
//! approved, and says honestly what became of it.
pub mod account;
pub mod mail;
pub mod people;
#[cfg(test)]
mod standin;
#[cfg(test)]
mod tests;

use crate::gateway::{Error, Kind};
use serde_json::Value;
use std::time::Duration;

/// Where Google is. Tests put a stand-in on this PC in its place.
#[derive(Clone)]
pub struct Google {
    pub signin: String,
    pub tokens: String,
    pub mail: String,
    pub people: String,
    /// The name its pass has in Credential Manager.
    pub slot: String,
    /// How long to wait for an answer; more for a large email.
    pub patience: Duration,
    /// How long Google may need to finish something it has not answered for.
    pub settle: Duration,
}

impl Google {
    pub fn real() -> Self {
        Google {
            signin: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            tokens: "https://oauth2.googleapis.com".into(),
            mail: "https://gmail.googleapis.com".into(),
            people: "https://people.googleapis.com".into(),
            slot: "google".into(),
            patience: Duration::from_secs(30),
            settle: Duration::from_secs(3),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The pass is no longer good: cancelled, unused for six months, or the password changed.
    SignIn,
    /// The two codes of the registration.
    Codes,
    Declined,
    NoPermission,
    NoContacts,
    NotSwitchedOn,
    Browser,
    TooLate,
    Storage,
    Gone,
    Differs,
    Limit,
    Busy,
    Offline,
    Silent,
    Rejected,
    Unexpected,
    Stopped,
}

impl std::fmt::Display for Problem {
    /// What the person reads.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Problem::SignIn => "Google no longer accepts this sign-in. Sign in to Gmail again in Settings.",
            Problem::Codes => "Google did not accept the two codes. Check that both are complete and belong together.",
            Problem::Declined => "You did not allow it on Google’s page, so Gmail is not connected.",
            Problem::NoPermission => "The permission for drafts was not ticked on Google’s page. EsyPilot needs it to write emails.",
            Problem::NoContacts => "EsyPilot may not look at your Google contacts. Type the email address instead.",
            Problem::NotSwitchedOn => "Google says a service is not switched on for your registration: “Gmail API” or “People API”.",
            Problem::Browser => "The sign-in page could not be opened.",
            Problem::TooLate => "The sign-in took longer than five minutes. Start it again.",
            Problem::Storage => "Windows Credential Manager could not be used, so the sign-in was not kept.",
            Problem::Gone => "This draft is no longer in Gmail.",
            Problem::Differs => "Gmail did not keep the draft as it was written, so EsyPilot will not send it. It is in your drafts.",
            Problem::Limit => "This Gmail account has reached a limit at Google. Try again later.",
            Problem::Busy => "Google is busy. Try again in a moment.",
            Problem::Offline => "EsyPilot could not reach Google. Check the internet connection.",
            Problem::Silent => "Google stopped answering.",
            Problem::Rejected => "Google did not accept the request. The log has the reason.",
            Problem::Unexpected => "Google answered in a way EsyPilot does not understand.",
            Problem::Stopped => "Stopped.",
        })
    }
}

/// A request that did not succeed.
struct Fail {
    problem: Problem,
    /// Google answered that it did not do it. Without this, it may have been done.
    refused: bool,
}

impl From<Fail> for Problem {
    fn from(f: Fail) -> Self {
        f.problem
    }
}

/// Google's word for an error: `{"error": "invalid_grant"}` from the sign-in, a reason inside `error` from the rest.
/// Its messages are left alone, since they can quote what was sent.
fn read_error(v: &Value) -> (Option<Kind>, String) {
    let e = &v["error"];
    let detail = e["details"].as_array().into_iter().flatten().find_map(|d| d["reason"].as_str());
    let words = [e.as_str(), detail, e["errors"][0]["reason"].as_str(), e["status"].as_str()];
    (None, words.into_iter().flatten().next().unwrap_or_default().into())
}

fn fail(what: &str, e: Error) -> Fail {
    warn!("gmail, {what}: {:?} ({})", e.kind, e.detail);
    let (status, word) = e.said.as_ref().map_or((0, ""), |(s, w)| (*s, w.as_str()));
    let problem = match (status, word) {
        (_, "invalid_grant") | (401, "authError" | "UNAUTHENTICATED" | "ACCESS_TOKEN_EXPIRED" | "CREDENTIALS_MISSING") => Problem::SignIn,
        (_, "invalid_client" | "unauthorized_client" | "deleted_client") => Problem::Codes,
        (_, "accessNotConfigured" | "SERVICE_DISABLED") => Problem::NotSwitchedOn,
        (429, _) | (403, "dailyLimitExceeded" | "rateLimitExceeded" | "userRateLimitExceeded" | "RATE_LIMIT_EXCEEDED") => Problem::Limit,
        (401, _) => Problem::SignIn,
        (403, _) => Problem::NoPermission,
        (404, _) => Problem::Gone,
        (408 | 500.., _) => Problem::Busy,
        (400..=499, _) => Problem::Rejected,
        _ => match e.kind {
            Kind::Network => Problem::Offline,
            Kind::Silent => Problem::Silent,
            _ => Problem::Unexpected,
        },
    };
    Fail { problem, refused: (400..=499).contains(&status) && status != 408 }
}

/// 256 random bits, in letters that may stand in an address.
fn random() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 32];
    ring::rand::SystemRandom::new().fill(&mut b).expect("Windows gives random numbers");
    b64url(&b)
}

fn b64url(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// Text without what cannot be seen: control characters, hidden direction marks, invisible letters. Joiners stay after
/// a letter or an emoji that uses them, since Hindi, Malayalam, Persian and many emoji need them.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        let joiner = matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}');
        let hidden = matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}');
        match c {
            '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            _ if joiner && out.chars().next_back().is_some_and(|p| !p.is_ascii() && !matches!(p, '\u{200c}' | '\u{200d}')) => out.push(c),
            _ if hidden || c.is_control() => {}
            _ => out.push(c),
        }
    }
    out
}
