//! Gmail and Google's contacts, through Google's own servers for AI programs (docs/milestones/m5-plan.md, D-064 to D-072).
//! Nothing here decides whether an email may go out: that is the person's click, asked for by the agent. This part makes
//! sure that what goes out is what was approved, and says honestly what became of it.
pub mod account;
pub mod mail;
pub mod people;
pub mod server;
pub mod settings;
pub mod trial;
#[cfg(test)]
pub(crate) mod standin;
#[cfg(test)]
pub(crate) mod tests;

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
    /// How long Google may need to have the contacts ready for the very first search.
    pub settle: Duration,
}

impl Google {
    pub fn real() -> Self {
        Google {
            signin: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            tokens: "https://oauth2.googleapis.com".into(),
            mail: "https://gmailmcp.googleapis.com".into(),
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
    /// The person said no to Google's own question before an email.
    SaidNo,
    NoPermission,
    NoContacts,
    NotSwitchedOn,
    /// The registration was made without the tick for AI programs.
    NotAgent,
    Browser,
    TooLate,
    Storage,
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
            Problem::SaidNo => "You did not allow it when Google asked.",
            Problem::NoPermission => "Sending and drafts were not both ticked on Google’s page. EsyPilot needs both to write emails.",
            Problem::NoContacts => "EsyPilot may not look at your Google contacts. Type the email address instead.",
            Problem::NotSwitchedOn => "Google says a service is not switched on for your registration.",
            Problem::NotAgent => "Google does not accept your registration for AI programs. Tick “Use this client for an AI-powered agent” there.",
            Problem::Browser => "The sign-in page could not be opened.",
            Problem::TooLate => "The sign-in took longer than five minutes. Start it again.",
            Problem::Storage => "Windows Credential Manager could not be used, so the sign-in was not kept.",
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

/// Google's word for an error: `{"error": "invalid_grant"}` from the sign-in; from its servers for AI programs a
/// reason in `google.com/error`, which may be missing, or only a sentence. A sentence can quote what was sent, so it is
/// looked at but never passed on.
fn read_error(v: &Value) -> (Option<Kind>, String) {
    let e = if v["error"].is_null() { &v["result"]["_meta"]["google.com/error"] } else { &v["error"] };
    let detail = e["details"].as_array().into_iter().flatten().find_map(|d| d["reason"].as_str());
    let text = v["result"]["content"][0]["text"].as_str().or(e["message"].as_str()).unwrap_or_default();
    let known = [("declined the confirmation request", "UserDeniedAction"), ("has not been used in project", "SERVICE_DISABLED"), ("it is disabled", "SERVICE_DISABLED"), ("administrator has blocked", "AdminPolicyBlock")];
    let known = known.iter().find(|k| text.contains(k.0)).map(|k| k.1);
    let code = e["code"].as_i64().map(|c| c.to_string());
    let words = [e.as_str(), detail, known, e["status"].as_str(), code.as_deref()];
    let first = words.into_iter().flatten().next().unwrap_or_default();
    (None, first.into())
}

fn fail(what: &str, e: Error) -> Fail {
    warn!("gmail, {what}: {:?} ({})", e.kind, e.detail);
    let (status, word) = e.said.as_ref().map_or((0, ""), |(s, w)| (*s, w.as_str()));
    let problem = match (status, word) {
        (_, "UserDeniedAction") => Problem::SaidNo,
        (_, "invalid_grant") => Problem::SignIn,
        (_, "invalid_client" | "unauthorized_client" | "deleted_client") => Problem::Codes,
        (_, "SERVICE_DISABLED") => Problem::NotSwitchedOn,
        (_, "AdminPolicyBlock") => Problem::Rejected,
        (429, _) => Problem::Limit,
        (401, _) => Problem::SignIn,
        (403, _) => Problem::NoPermission,
        (408 | 500.., _) => Problem::Busy,
        (400..=499, _) => Problem::Rejected,
        _ => match e.kind {
            Kind::Network => Problem::Offline,
            Kind::Silent => Problem::Silent,
            Kind::Rejected => Problem::Rejected,
            _ => Problem::Unexpected,
        },
    };
    let told = matches!(word, "UserDeniedAction" | "SERVICE_DISABLED" | "AdminPolicyBlock");
    let never = e.detail == crate::gateway::http::UNREACHED;
    Fail { problem, refused: told || never || (400..=499).contains(&status) && status != 408 }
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
