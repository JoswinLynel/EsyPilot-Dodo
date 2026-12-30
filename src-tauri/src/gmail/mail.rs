//! Emails as Gmail drafts: written, read back, compared, sent once. https://developers.google.com/workspace/gmail/api/guides/drafts
use super::account::Account;
use super::people::{valid, Person};
use super::{random, visible, Fail, Problem};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use reqwest::Method;
use serde_json::Value;

const DRAFTS: &str = "/gmail/v1/users/me/drafts";
const MAX_FILES: usize = 20 * 1024 * 1024;

pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// An email as it is shown and as it goes out. It is only made by `new`, so what is in it has been checked.
/// It has no `Debug`, so that it cannot be logged by accident.
pub struct Email {
    from: String,
    to: Vec<Person>,
    cc: Vec<Person>,
    subject: String,
    text: String,
    files: Vec<File>,
}

impl Email {
    pub fn new(from: &str, to: Vec<Person>, cc: Vec<Person>, subject: &str, text: &str, files: Vec<File>) -> Result<Self, String> {
        if to.is_empty() {
            return Err("The email has no recipient.".into());
        }
        if !valid(from) || to.iter().chain(&cc).any(|p| !valid(&p.address)) {
            return Err("An email address is not complete.".into());
        }
        let subject = visible(subject).trim().to_string();
        if subject.contains('\n') {
            return Err("The subject has more than one line.".into());
        }
        if files.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_FILES {
            return Err("The files are larger than 20 MB together.".into());
        }
        let named = |all: Vec<Person>| all.into_iter().map(|p| Person { name: spoken(&p.name), ..p }).collect();
        let files = files.into_iter().map(|f| File { name: one_line(&f.name), ..f }).collect();
        Ok(Email { from: from.into(), to: named(to), cc: named(cc), subject, text: visible(text).trim_end().into(), files })
    }

    pub fn to(&self) -> &[Person] {
        &self.to
    }
    pub fn cc(&self) -> &[Person] {
        &self.cc
    }
    pub fn subject(&self) -> &str {
        &self.subject
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn files(&self) -> &[File] {
        &self.files
    }

    /// The email in the format every mail program reads.
    pub(super) fn message(&self) -> Vec<u8> {
        let list = |all: &[Person]| all.iter().map(mailbox).collect::<Vec<_>>().join(",\r\n ");
        let mut out = format!("From: <{}>\r\nTo: {}\r\n", self.from, list(&self.to));
        if !self.cc.is_empty() {
            out += &format!("Cc: {}\r\n", list(&self.cc));
        }
        out += &format!("Subject: {}\r\nMIME-Version: 1.0\r\n", header(&self.subject));
        let text = part(&self.text);
        if self.files.is_empty() {
            return (out + &text).into_bytes();
        }
        let line = random();
        out += &format!("Content-Type: multipart/mixed; boundary=\"{line}\"\r\n\r\n--{line}\r\n{text}\r\n");
        for f in &self.files {
            out += &format!("--{line}\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment{}\r\n\r\n{}\r\n", filename(&f.name), lines(&f.bytes));
        }
        out += &format!("--{line}--\r\n");
        out.into_bytes()
    }
}

fn one_line(s: &str) -> String {
    visible(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A person's name without the signs of an address line, so that no name can pose as another address.
fn spoken(name: &str) -> String {
    one_line(&name.replace('"', "'").replace(['<', '>', '@'], " "))
}

/// Base64 in lines of 76, as mail wants it.
fn lines(b: &[u8]) -> String {
    b.chunks(57).map(|c| STANDARD.encode(c)).collect::<Vec<_>>().join("\r\n")
}

fn part(text: &str) -> String {
    let plain = text.is_ascii() && text.lines().all(|l| l.len() < 900);
    let (how, body) = if plain { ("7bit", text.replace('\n', "\r\n")) } else { ("base64", lines(text.replace('\n', "\r\n").as_bytes())) };
    format!("Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: {how}\r\n\r\n{body}\r\n")
}

/// A header's text: as it is when it is short and simple, otherwise encoded.
fn header(s: &str) -> String {
    if s.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) && s.len() < 200 && !s.contains("=?") { s.into() } else { encoded(s) }
}

/// The encoding for headers (RFC 2047), in pieces short enough for a line.
fn encoded(s: &str) -> String {
    let mut words = vec![String::new()];
    for c in s.chars() {
        if words[words.len() - 1].len() + c.len_utf8() > 42 {
            words.push(String::new());
        }
        words.last_mut().expect("never empty").push(c);
    }
    words.iter().map(|w| format!("=?UTF-8?B?{}?=", STANDARD.encode(w))).collect::<Vec<_>>().join("\r\n ")
}

fn mailbox(p: &Person) -> String {
    // A comma or a quote in a name would mean something in an address line, so such names are encoded.
    let simple = p.name.bytes().all(|b| b.is_ascii_alphanumeric() || b" .'-".contains(&b)) && p.name.len() < 100;
    match p.name.as_str() {
        "" => format!("<{}>", p.address),
        n if simple => format!("\"{n}\" <{}>", p.address),
        n => format!("{}\r\n <{}>", encoded(n), p.address),
    }
}

/// The file's name in pieces short enough for a header line (RFC 2231).
fn filename(name: &str) -> String {
    let coded: Vec<String> = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    coded.chunks(20).enumerate().map(|(i, c)| format!(";\r\n filename*{i}*={}{}", if i == 0 { "UTF-8''" } else { "" }, c.concat())).collect()
}

/// A draft as Gmail has it now.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Seen {
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text: String,
    /// Names and sizes. Their contents may not be read with the permission EsyPilot has.
    pub files: Vec<(String, u64)>,
    /// It has bold, links or the like, which EsyPilot would lose.
    pub formatted: bool,
    /// It has something EsyPilot cannot show: hidden recipients, pictures in the text, an unknown part.
    pub more: bool,
}

impl Seen {
    fn new(message: &Value) -> Self {
        let p = &message["payload"];
        let get = |name: &str| {
            let all = p["headers"].as_array().into_iter().flatten().filter(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)));
            all.filter_map(|h| h["value"].as_str()).collect::<Vec<_>>().join(", ")
        };
        let mut s = Seen { from: addresses(&get("From")), to: addresses(&get("To")), cc: addresses(&get("Cc")), subject: get("Subject"), more: !get("Bcc").is_empty(), ..Seen::default() };
        let mut text = None;
        s.part(p, false, &mut text);
        s.more |= text.is_none();
        s.text = text.unwrap_or_default();
        s
    }

    /// What the stand-in was given to send.
    #[cfg(test)]
    pub fn new_for_test(raw: &[u8]) -> Self {
        Seen::new(&serde_json::json!({ "payload": super::standin::payload(raw) }))
    }

    fn part(&mut self, p: &Value, choice: bool, text: &mut Option<String>) {
        let kind = p["mimeType"].as_str().unwrap_or_default();
        let name = p["filename"].as_str().unwrap_or_default();
        if !name.is_empty() {
            self.files.push((name.into(), p["body"]["size"].as_u64().unwrap_or(0)));
        } else if kind.starts_with("multipart/") {
            for inner in p["parts"].as_array().into_iter().flatten() {
                self.part(inner, kind == "multipart/alternative", text);
            }
        } else if kind == "text/plain" && text.is_none() {
            let data = p["body"]["data"].as_str().unwrap_or_default();
            *text = URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok().and_then(|b| String::from_utf8(b).ok()).map(|t| t.replace("\r\n", "\n").trim_end().to_string());
        } else if kind == "text/html" && choice {
            self.formatted = true;
        } else {
            self.more = true;
        }
    }

    /// Whether this is the email that was written, down to the letter.
    pub fn is(&self, e: &Email) -> bool {
        let same = |seen: &[String], all: &[Person]| seen.iter().map(String::as_str).eq(all.iter().map(|p| p.address.as_str()));
        !self.formatted
            && !self.more
            && self.from == [e.from.as_str()]
            && same(&self.to, &e.to)
            && same(&self.cc, &e.cc)
            && self.subject == e.subject
            && self.text == e.text
            && self.files.iter().map(|f| (f.0.as_str(), f.1)).eq(e.files.iter().map(|f| (f.name.as_str(), f.bytes.len() as u64)))
    }
}

/// The addresses in a header such as `"Moss, Cecilia" <c@example.com>, d@example.com`. A comma in a name does not end
/// it, with or without quotes: a piece without an address belongs to the next one.
fn addresses(list: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    for piece in list.split(',') {
        if all[all.len() - 1].contains('@') {
            all.push(String::new());
        }
        *all.last_mut().expect("never empty") += piece;
    }
    let bare = |a: &String| a.rfind('<').map_or(a.as_str(), |i| a[i + 1..].trim_end().trim_end_matches('>')).trim().to_string();
    all.iter().map(bare).filter(|a| !a.is_empty()).collect()
}

/// What became of an email that was to be sent. Only `Yes` may be told as "sent".
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// Google says it is among the sent emails.
    Yes,
    /// It was not sent, and the draft is still there.
    No(Problem),
    /// Somebody changed the draft since; nothing was sent.
    Changed(Seen),
    /// The draft was already gone before sending; nothing was sent now.
    Gone,
    /// The answer was lost and the draft is gone, which is what sending does to it.
    Probably,
    Unknown,
}

/// Google's names for drafts. Anything else, such as a path, is not looked up.
fn name(id: &str) -> Result<&str, Problem> {
    let fine = !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if fine { Ok(id) } else { Err(Problem::Unexpected) }
}

impl Account {
    /// Puts the email into Gmail's drafts, or in place of the draft `old`, and reads it back. Gives the draft's name.
    pub async fn write(&self, email: &Email, old: Option<&str>) -> Result<String, Problem> {
        let (method, path) = match old {
            Some(id) => (Method::PUT, format!("/upload{DRAFTS}/{}?uploadType=media", name(id)?)),
            None => (Method::POST, format!("/upload{DRAFTS}?uploadType=media")),
        };
        let v = self.call("write draft", &self.mail, method, &path, "message/rfc822", email.message()).await?;
        let id = name(v["id"].as_str().unwrap_or_default())?.to_string();
        match self.read(&id).await? {
            Some(seen) if seen.is(email) => Ok(id),
            Some(_) => Err(Problem::Differs),
            None => Err(Problem::Gone),
        }
    }

    /// The draft as it is now; `None` if there is none by this name.
    pub async fn read(&self, id: &str) -> Result<Option<Seen>, Problem> {
        let path = format!("{DRAFTS}/{}?format=full", name(id)?);
        match self.call("read draft", &self.mail, Method::GET, &path, "", vec![]).await {
            Ok(v) if v["message"]["payload"].is_object() => Ok(Some(Seen::new(&v["message"]))),
            Ok(_) => Err(Problem::Unexpected),
            Err(Fail { problem: Problem::Gone, .. }) => Ok(None),
            Err(f) => Err(f.problem),
        }
    }

    /// Sends `email`, which the person has approved, as the draft `id`. What goes out is `email` itself, whatever the
    /// draft holds by then. Google removes a draft when it sends it, so the same draft cannot go out twice. The caller
    /// saves the step first: once this has begun it cannot be called back.
    pub async fn send(&self, id: &str, email: &Email) -> Sent {
        match self.read(id).await {
            Err(p) => return Sent::No(p),
            Ok(None) => return Sent::Gone,
            Ok(Some(seen)) if !seen.is(email) => return Sent::Changed(seen),
            Ok(Some(_)) => {}
        }
        let line = random();
        let mut body = format!("--{line}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n--{line}\r\nContent-Type: message/rfc822\r\n\r\n", serde_json::json!({ "id": id })).into_bytes();
        body.extend(email.message());
        body.extend(format!("\r\n--{line}--\r\n").bytes());
        let path = format!("/upload{DRAFTS}/send?uploadType=multipart");
        match self.call("send", &self.mail, Method::POST, &path, &format!("multipart/related; boundary={line}"), body).await {
            Ok(v) if v["labelIds"].as_array().is_some_and(|l| l.iter().any(|l| l == "SENT")) => Sent::Yes,
            Err(Fail { problem: Problem::Gone, .. }) => Sent::Gone,
            Err(f) if f.refused => Sent::No(f.problem),
            Ok(_) => {
                warn!("gmail: Google took the email but did not say it was sent");
                self.became(id).await
            }
            Err(_) => self.became(id).await,
        }
    }

    /// What became of a draft whose sending was cut off, now or before EsyPilot was closed. Looks twice, because Google
    /// may still be working on it.
    pub async fn became(&self, id: &str) -> Sent {
        for last in [false, true] {
            tokio::time::sleep(self.google.settle).await;
            match self.read(id).await {
                Ok(None) => return Sent::Probably,
                Ok(Some(_)) if last => return Sent::No(Problem::Silent),
                Ok(Some(_)) => {}
                Err(_) => return Sent::Unknown,
            }
        }
        Sent::Unknown
    }
}
