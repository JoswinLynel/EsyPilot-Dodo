//! Emails: handed to Google once, as they stand on the card, or kept as a draft when that was asked for.
use super::account::Account;
use super::people::{valid, Person};
use super::server::{Answer, Question, Reply};
use super::{visible, Problem};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// Gmail takes 25 MB, and files grow by a third on the way.
pub const MAX_FILES: usize = 18 * 1024 * 1024;

pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// An email as it is shown and as it goes out. It is only made by `new`, so what is in it has been checked.
/// It has no `Debug`, so that it cannot be logged by accident.
pub struct Email {
    to: Vec<Person>,
    cc: Vec<Person>,
    subject: String,
    text: String,
    files: Vec<File>,
    /// It went out, may have gone out, or is on its way.
    gone: AtomicBool,
}

impl Email {
    pub fn new(to: Vec<Person>, cc: Vec<Person>, subject: &str, text: &str, files: Vec<File>) -> Result<Self, String> {
        if to.is_empty() {
            return Err("The email has no recipient.".into());
        }
        if to.iter().chain(&cc).any(|p| !valid(&p.address)) {
            return Err("An email address is not complete.".into());
        }
        let subject = visible(subject).trim().to_string();
        if subject.contains('\n') {
            return Err("The subject has more than one line.".into());
        }
        if files.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_FILES {
            return Err("The files are larger than 18 MB together.".into());
        }
        let named = |all: Vec<Person>| all.into_iter().map(|p| Person { name: spoken(&p.name), ..p }).collect();
        let files = files.into_iter().map(|f| File { name: one_line(&f.name), ..f }).collect();
        Ok(Email { to: named(to), cc: named(cc), subject, text: visible(text).trim_end().into(), files, gone: AtomicBool::new(false) })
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

    /// The form Google's server takes. Names of people are not part of it, only their addresses.
    fn form(&self) -> Value {
        let list = |all: &[Person]| json!(all.iter().map(|p| &p.address).collect::<Vec<_>>());
        let files: Vec<_> = self.files.iter().map(|f| json!({ "filename": f.name, "content": STANDARD.encode(&f.bytes) })).collect();
        json!({ "to": list(&self.to), "cc": list(&self.cc), "subject": self.subject, "body": self.text, "attachments": files })
    }
}

fn one_line(s: &str) -> String {
    visible(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A person's name without the signs of an address line, so that no name can pose as another address.
fn spoken(name: &str) -> String {
    one_line(&name.replace('"', "'").replace(['<', '>', '@'], " "))
}

/// What became of an email that was to be sent. Only `Yes` may be told as "sent".
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// Google took it and gave it a number.
    Yes,
    /// Nothing was sent yet: Google wants to hear from the person first.
    Asks(Question),
    /// It was not sent.
    No(Problem),
    /// The answer was lost, so it may have been sent. Only the person can look, in Gmail under Sent.
    Unknown,
    /// This email has already been handed over; nothing was done now.
    Already,
}

impl Account {
    /// Sends `email`, which the person has approved. The caller saves the step first: once this has begun it cannot be
    /// called back. The same email goes to Google again only after Google said that it was not sent, or with the
    /// person's `answer` to Google's question.
    pub async fn send(&self, email: &Email, answer: Option<Answer>) -> Sent {
        if email.gone.swap(true, SeqCst) {
            return Sent::Already;
        }
        let refused = answer.as_ref().is_some_and(Answer::is_no);
        let sent = match self.tool(&self.mail, "send_message", email.form(), answer.as_ref()).await {
            Ok(Reply::Done(v)) if v["id"].as_str().is_some_and(|i| !i.is_empty()) => Sent::Yes,
            Ok(Reply::Done(_)) => Sent::Unknown,
            Ok(Reply::Asks(_)) | Err(_) if refused => Sent::No(Problem::SaidNo),
            Ok(Reply::Asks(q)) => Sent::Asks(q),
            Err(f) if f.refused => Sent::No(f.problem),
            Err(_) => Sent::Unknown,
        };
        email.gone.store(matches!(sent, Sent::Yes | Sent::Unknown), SeqCst);
        sent
    }

    /// Puts the email into Gmail's drafts. EsyPilot has no permission to read it there or to change it later. `false`:
    /// the answer was lost, so it may be there.
    pub async fn keep_draft(&self, email: &Email) -> Result<bool, Problem> {
        match self.tool(&self.mail, "create_draft", email.form(), None).await {
            Ok(Reply::Done(v)) => Ok(v["id"].as_str().is_some_and(|i| !i.is_empty())),
            Ok(Reply::Asks(_)) => Err(Problem::Unexpected), // nothing was done yet
            Err(f) if f.refused => Err(f.problem),
            Err(_) => Ok(false),
        }
    }
}
