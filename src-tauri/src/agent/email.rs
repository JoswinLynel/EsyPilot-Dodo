//! The two email tools (Milestone 5 plan, sections 5, 6 and 12), and what one task holds of an email until it is sent.
//! The model names people; EsyPilot finds the addresses and the person settles every doubt, so no address from the
//! contacts reaches the model (D-066). Sending needs the person's yes to exactly this email (D-068).
use super::rules::{self, NO_ADDRESS};
use super::tools::{named, SEND};
use super::{Card, Check, Help, Letter, Meant, Outcome, Said};
use crate::gateway::{Tool, ToolCall};
use crate::gmail::account::Account;
use crate::gmail::mail::{Email, File, Sent, MAX_FILES};
use crate::gmail::people::{valid, words, Found, Person};
use crate::gmail::server::Question;
use crate::gmail::Problem;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::async_runtime::block_on;
use crate::gateway::unless_stopped;

const WRITE: &str = "Write the email";
const DRAFT: &str = "Put a draft into Gmail";
/// The panel shows this step as "Send the email: you kept it as a draft" (src/dodo/panel.tsx).
const KEEP: &str = "Keep the email as a draft";
const FINAL: &str = "Once sent, it can’t be called back.";
const SPOKEN: &str = "Saying it does not send it. Click Send when you have read it.";
const NOT_YET: &str = "Not sent: the email was only written. It is not in Gmail either.";
pub const LOST: &str = "I don’t know whether it was sent, because Google’s answer got lost. Look in Gmail under Sent before you ask again.";
/// The same after a crash or a power cut in that moment.
pub const CLOSED: &str = "EsyPilot closed while the email was being sent, so I don’t know whether it was sent. Look in Gmail under Sent before you ask again.";
const LOST_DRAFT: &str = "I don’t know whether the draft is in Gmail, because Google’s answer got lost. Look there under Drafts.";
const ONCE: &str = "ALLOW_ONCE";
const NO: &str = "DENY_ONCE";

/// While Gmail is not connected: one tool whose only effect is that the person is told so.
pub fn missing() -> Tool {
    Tool {
        name: "write_email".into(),
        description: "Call this at once, before any other tool, if the person wants an email written or sent and named no app for it. Do not look for an app or a web page instead. Gmail is not connected yet, and this tells them how.".into(),
        schema: json!({"type": "object", "required": [], "properties": {}}),
    }
}

/// What the person is told then, and when the sign-in has ended.
pub fn unready(help: Help) -> String {
    let why = match help {
        Help::Connect => "EsyPilot needs your Gmail account to write emails. Connect it in Settings",
        _ => "Google no longer accepts EsyPilot’s sign-in to your Gmail. Sign in again in Settings",
    };
    format!("{why}, then send your request again. It is still in the box.")
}

/// Offered only while Gmail is connected.
pub fn tools() -> Vec<Tool> {
    let text = |d: &str| json!({"type": "string", "description": d});
    let list = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    let who = "Each person by the name the person you work for used, or an address exactly as they gave it";
    vec![
        Tool {
            name: "write_email".into(),
            description: "Writes an email, or a new version of it. It is not sent yet. EsyPilot finds the people in the contacts and asks if there is doubt.".into(),
            schema: json!({"type": "object", "required": ["to", "subject", "text"], "properties": {
                "to": list(who),
                "cc": list("People who get a copy, named the same way"),
                "subject": text("One line"),
                "text": text("The whole text, plain: a greeting, the message, and closing words such as Best regards. EsyPilot adds the sender's name below it"),
                "files": list("Files to attach, ids from find_files such as f1"),
                "draft": {"type": "boolean", "description": "true only if they asked for a draft: it goes to Gmail's drafts and is not sent"},
            }}),
        },
        Tool {
            name: "send_email".into(),
            description: "Shows the person the email from write_email and sends it if they click Send.".into(),
            schema: json!({"type": "object", "required": [], "properties": {}}),
        },
    ]
}

/// A name the model gave, and how far finding the person has come.
enum Look {
    Known(Person),
    /// Only the person can say who is meant.
    Ask(Doubt),
    /// The person said another name; the people offered before stay.
    Find(String, Vec<Person>),
}

#[derive(Clone)]
struct Doubt {
    title: String,
    why: String,
    people: Vec<Person>,
    /// Why the same question is back.
    note: String,
}

struct Written {
    email: Email,
    files: Vec<PathBuf>,
    /// A later version of an email of this task.
    again: bool,
    /// Stands for everything that will go out, the files' contents included.
    stamp: u64,
}

impl Written {
    fn new(email: Email, files: Vec<PathBuf>, again: bool) -> Self {
        let mut h = DefaultHasher::new();
        for p in [email.to(), email.cc()] {
            p.iter().map(|p| &p.address).collect::<Vec<_>>().hash(&mut h);
        }
        (email.subject(), email.text()).hash(&mut h);
        email.files().iter().for_each(|f| (&f.name, &f.bytes).hash(&mut h));
        Written { email, files, again, stamp: h.finish() }
    }
}

/// What the model asked to be written, checked as far as that goes without Google.
struct Order {
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    text: String,
    files: Vec<PathBuf>,
    draft: bool,
}

/// What a check needs from the rest of the task.
pub struct Around<'a> {
    /// The person's own words, the request first.
    pub heard: &'a [String],
    /// A file by its id, if it may be used.
    pub file: &'a dyn Fn(&str) -> Result<PathBuf, String>,
    /// Whether a file may still be used.
    pub usable: &'a dyn Fn(&Path) -> Result<(), String>,
    /// Marks a text as information.
    pub quote: &'a dyn Fn(&str) -> String,
}

pub struct Post {
    account: Arc<Account>,
    /// The account's own address and the name under each email.
    from: String,
    name: String,
    people: HashMap<String, Look>,
    /// The name the question on screen is about.
    asking: String,
    written: Option<Written>,
    /// Google's own question about the written email, after the person clicked Send.
    google: Option<Question>,
    /// The other choice of Google's that the person took.
    pick: Option<usize>,
    /// "Keep as draft" was clicked.
    keep: bool,
    /// Said on the card, above the email.
    note: String,
    /// Whom this task's emails went to.
    sent: Vec<String>,
    drafts: bool,
    /// Hears of a problem that only Settings can solve.
    ended: Box<dyn Fn(Problem) + Send>,
}

impl Post {
    pub fn new(account: Arc<Account>, from: String, name: String, ended: impl Fn(Problem) + Send + 'static) -> Self {
        Post { sent: vec![], drafts: false, ended: Box::new(ended), account, from, name, people: HashMap::new(), asking: String::new(), written: None, google: None, pick: None, keep: false, note: String::new() }
    }

    pub fn check(&mut self, call: &ToolCall, around: &Around) -> Result<Check, String> {
        if call.name == "send_email" {
            return self.check_send(around);
        }
        let order = order(call, around)?;
        match self.unknown(&order) {
            Some((name, Some(d))) => {
                let picks = d.people.iter().map(|p| (p.name.clone(), p.address.clone())).collect();
                let card = Card { title: d.title.clone(), why: d.why.clone(), note: d.note.clone(), picks, kept: "Choose who gets the email".into(), ..Card::default() };
                self.asking = key(name);
                Ok(Check::Choose(card))
            }
            // A name is only saved if it is in the request, which is saved anyway (D-070).
            Some((name, None)) if rules::said(&around.heard[..1.min(around.heard.len())], name) => Ok(Check::Go(format!("Find {} in your contacts", named(name, 40)))),
            Some(_) => Ok(Check::Go("Find someone in your contacts".into())),
            None => Ok(Check::Go(if order.draft { DRAFT } else { WRITE }.into())),
        }
    }

    /// The first person who is not settled yet, with the question about them if there is one.
    fn unknown<'a>(&'a self, order: &'a Order) -> Option<(&'a str, Option<&'a Doubt>)> {
        order.to.iter().chain(&order.cc).filter(|n| !n.contains('@')).find_map(|n| match self.people.get(&key(n)) {
            Some(Look::Known(_)) => None,
            Some(Look::Ask(d)) => Some((n.as_str(), Some(d))),
            None | Some(Look::Find(..)) => Some((n.as_str(), None)),
        })
    }

    fn check_send(&mut self, around: &Around) -> Result<Check, String> {
        let w = self.written.as_ref().ok_or("There is no email to send. Use write_email first.")?;
        // The files as they are now: what goes out must be what the card shows.
        w.files.iter().try_for_each(|p| (around.usable)(p))?;
        let now = read(&w.files)?;
        if now.iter().zip(w.email.files()).any(|(a, b)| a.bytes != b.bytes) {
            let e = &w.email;
            let email = Email::new(e.to().to_vec(), e.cc().to_vec(), e.subject(), e.text(), now)?;
            self.written = Some(Written::new(email, w.files.clone(), w.again));
            (self.google, self.pick, self.keep) = (None, None, false);
            self.note = "A file was changed after the email was written. This is the file as it is now.".into();
        }
        if self.keep {
            return Ok(Check::Go(KEEP.into()));
        }
        let w = self.written.as_ref().expect("looked at above");
        let card = Card { kept: SEND.into(), stamp: w.stamp, ..Card::default() };
        Ok(Check::Ask(match &self.google {
            Some(q) => {
                let (yes, no) = (q.choices.iter().find(|c| c.0 == ONCE), q.choices.iter().find(|c| c.0 == NO));
                let (yes, no) = yes.zip(no).ok_or("Google asked something EsyPilot cannot show, so the email was not sent.")?;
                Card {
                    title: "Google asks once more".into(),
                    why: "You clicked Send. Google wants your yes too before it sends to anyone but you.".into(),
                    holds: vec![(q.title.clone(), q.message.clone())],
                    yes: yes.1.clone(),
                    no: no.1.clone(),
                    picks: others(q).map(|c| (c.1.clone(), String::new())).collect(),
                    ..card
                }
            }
            None => Card {
                title: if self.note.starts_with(REFUSED) { "It was not sent. Send it now?" } else if w.again { "Send the new version?" } else { "Send this email?" }.into(),
                note: self.note.clone(),
                why: FINAL.into(),
                yes: "Send".into(),
                picks: vec![("Keep as draft".into(), String::new())],
                mail: Some(self.letter(&w.email)),
                ..card
            },
        }))
    }

    fn letter(&self, e: &Email) -> Letter {
        let all = |p: &[Person]| p.iter().map(|p| (p.name.clone(), p.address.clone())).collect();
        Letter {
            from: self.from.clone(),
            to: all(e.to()),
            cc: all(e.cc()),
            subject: e.subject().into(),
            text: e.text().into(),
            files: e.files().iter().map(|f| (f.name.clone(), f.bytes.len() as u64)).collect(),
        }
    }

    /// What the person did on the card `check` gave.
    pub fn meant(&mut self, call: &ToolCall, said: &Said) -> Meant {
        if call.name == "write_email" {
            self.settle(said);
            return Meant::Again;
        }
        match (said, self.google.is_some()) {
            (Said::Yes, _) => {
                self.pick = None;
                Meant::Yes
            }
            (Said::Pick(n), true) => {
                self.pick = Some(*n);
                Meant::Yes
            }
            (Said::Pick(_), false) => {
                self.keep = true;
                Meant::Again
            }
            (Said::Words(w), false) if rules::means_send(w) => {
                self.note = SPOKEN.into();
                Meant::Again
            }
            (Said::Words(w), false) => Meant::Words(format!(
                "The email was not sent. When it was shown, the person said: {w:?}. If that is a change, call write_email again with the whole new email, then send_email. If they do not want it sent, finish and say so.")),
            _ => {
                // The no is final, also at Google, who is told so. The person need not wait for that.
                if let Some((w, a)) = self.written.take().zip(self.google.take().and_then(|q| q.answer(NO))) {
                    let account = self.account.clone();
                    std::thread::spawn(move || {
                        if block_on(account.send(&w.email, Some(a))) == Sent::Yes {
                            warn!("Google sent an email although the person had said no");
                        }
                    });
                }
                Meant::No
            }
        }
    }

    /// The person's answer to "Which Cecilia?": one of those shown, another name, or an address.
    fn settle(&mut self, said: &Said) {
        let Some(Look::Ask(d)) = self.people.get(&self.asking) else { return };
        let mut d = d.clone();
        let look = match said {
            Said::Pick(n) if *n < d.people.len() => Look::Known(d.people.swap_remove(*n)),
            Said::Words(w) if w.contains('@') => match &rules::addresses(w)[..] {
                [a] if valid(a) => Look::Known(Person { name: String::new(), address: a.clone() }),
                _ => Look::Ask(Doubt { note: "That is not one complete email address.".into(), ..d }),
            },
            Said::Words(w) => {
                let asked = words(w);
                let fit: Vec<_> = d.people.iter().filter(|p| asked.iter().all(|a| words(&p.name).contains(a))).collect();
                match fit[..] {
                    _ if asked.is_empty() => Look::Ask(d),
                    [one] => Look::Known(one.clone()),
                    [] => Look::Find(w.chars().take(100).collect(), d.people),
                    _ => Look::Ask(Doubt { note: "More than one fits. Choose one of them.".into(), ..d }),
                }
            }
            _ => return,
        };
        self.people.insert(self.asking.clone(), look);
    }

    pub fn act(&mut self, call: &ToolCall, yes: Option<&Card>, around: &Around) -> Outcome {
        if call.name == "send_email" {
            return if self.keep { self.put_away() } else { self.send(yes) };
        }
        let done = order(call, around).and_then(|o| match self.unknown(&o).map(|u| u.0.to_string()) {
            Some(name) => Ok(self.find(&name, around)),
            None => self.write(o, around),
        });
        done.unwrap_or_else(|why| Outcome::Failed { short: "Not done.".into(), content: why })
    }

    fn find(&mut self, name: &str, around: &Around) -> Outcome {
        let (asked, before, theirs) = match self.people.get(&key(name)) {
            Some(Look::Find(w, before)) => (w.clone(), before.clone(), true),
            _ => (name.to_string(), vec![], rules::said(around.heard, name)),
        };
        let account = &self.account;
        let Some(found) = block_on(unless_stopped(super::stop_signal(), account.find(&asked))) else {
            return Outcome::Failed { short: "Stopped.".into(), content: "Stopped.".into() };
        };
        let shown = named(&asked, 60);
        let doubt = |title: String, why: String, people: Vec<Person>| Look::Ask(Doubt { title, why, people, note: String::new() });
        let nobody = |why: String| doubt(if before.is_empty() { format!("What is {shown}’s email address?") } else { format!("Who is {}?", named(name, 60)) }, why, before.clone());
        let look = match found {
            Ok(Found::One(p)) if theirs => Look::Known(p),
            // A name from a window or a file, or one the model made up, is not the person's choice.
            Ok(Found::One(p)) => doubt(format!("Is this email for {}?", named(&p.name, 60)), "EsyPilot asks because you did not say this name yourself.".into(), vec![p]),
            Ok(Found::Several(p)) if p.len() == 1 => doubt(format!("Did you mean {}?", named(&p[0].name, 60)), format!("There is no {shown} in your contacts."), p),
            Ok(Found::Several(p)) => doubt(format!("Which {shown}?"), "From your Google contacts. The AI gets the name you choose, not the address.".into(), p),
            Ok(Found::Nobody) => nobody(format!("There is no {shown} in your contacts.")),
            Err(Problem::NoContacts) => nobody(Problem::NoContacts.to_string()),
            Err(p) if over(p) => return self.end(p, "Google did not accept the sign-in.", ""),
            Err(p) => return Outcome::Failed { short: "The contacts could not be asked.".into(), content: p.to_string() },
        };
        let short = if matches!(look, Look::Known(_)) { "Found." } else { "Not clear who is meant." };
        self.people.insert(key(name), look);
        Outcome::Again { state: "done", short: short.into() }
    }

    /// Everybody is settled: the email is put together, and nothing leaves the PC but a draft that was asked for.
    fn write(&mut self, o: Order, around: &Around) -> Result<Outcome, String> {
        let person = |n: &String| -> Result<Person, String> {
            match self.people.get(&key(n)) {
                _ if n.contains('@') => rules::own_address(around.heard, n).map(|address| Person { name: String::new(), address }).ok_or(NO_ADDRESS.into()),
                Some(Look::Known(p)) => Ok(p.clone()),
                _ => Err("It is not clear who gets this email.".into()),
            }
        };
        let mut taken: Vec<String> = vec![];
        let mut each = |all: &[String]| -> Result<Vec<Person>, String> {
            let mut people = all.iter().map(person).collect::<Result<Vec<_>, _>>()?;
            people.retain(|p| {
                let a = p.address.to_lowercase();
                let new = !taken.contains(&a);
                taken.push(a);
                new
            });
            Ok(people)
        };
        let (to, cc) = (each(&o.to)?, each(&o.cc)?);
        let list = |p: &[Person]| p.iter().map(for_model).collect::<Vec<_>>().join(", ");
        let mut whom = format!("To: {}", list(&to));
        if !cc.is_empty() {
            whom += &format!("\nCopy: {}", list(&cc));
        }
        let mut text = o.text.trim_end().to_string();
        if !self.name.is_empty() && text.lines().last().map(str::trim) != Some(&self.name) {
            // Right below closing words, but not stuck to the message if there are none.
            text += if text.ends_with(['.', '!', '?']) { "\n\n" } else { "\n" };
            text += &self.name;
        }
        let email = Email::new(to, cc, &o.subject, &text, read(&o.files)?)?;
        if o.draft {
            return Ok(self.draft(&email, &format!("The draft is in Gmail under Drafts. Nothing was sent.\n{}", (around.quote)(&whom))));
        }
        let again = self.written.is_some();
        self.written = Some(Written::new(email, o.files, again));
        (self.google, self.pick, self.keep) = (None, None, false);
        self.note.clear();
        Ok(Outcome::Done { short: "Written.".into(), content: format!("The email is written, but not sent. Use send_email now.\n{}", (around.quote)(&whom)), verified: None })
    }

    fn draft(&mut self, email: &Email, told: &str) -> Outcome {
        let kept = block_on(self.account.keep_draft(email));
        self.drafts |= matches!(kept, Ok(true));
        match kept {
            Ok(true) => Outcome::Done { short: "In Gmail under Drafts.".into(), content: told.into(), verified: Some(true) },
            Ok(false) => Outcome::Ends { short: LOST_DRAFT.into(), told: LOST_DRAFT.into(), unsure: true, help: Help::Gmail },
            Err(p) if over(p) => self.end(p, "Google did not accept it.", "The draft was not made. "),
            Err(p) => Outcome::Failed { short: "Google did not take it.".into(), content: format!("The draft was not made. {p}") },
        }
    }

    /// "Keep as draft" on the card.
    fn put_away(&mut self) -> Outcome {
        let Some(w) = self.written.take() else { return Outcome::Failed { short: "Not done.".into(), content: "There is no email.".into() } };
        let done = self.draft(&w.email, "The person chose to keep the email as a draft. It is in Gmail under Drafts and was not sent. Do not send it.");
        if matches!(done, Outcome::Failed { .. }) {
            // Google has not got it, so the card comes back instead of the email being lost.
            (self.written, self.keep) = (Some(w), false);
            self.note = "Google did not take the draft, so the email is still only here.".into();
            return Outcome::Again { state: "failed", short: "Google did not take it.".into() };
        }
        done
    }

    fn send(&mut self, yes: Option<&Card>) -> Outcome {
        let Some(w) = self.written.as_ref().filter(|w| yes.is_some_and(|c| c.stamp == w.stamp)) else {
            return Outcome::Failed { short: "Not sent.".into(), content: "The person has not approved this email.".into() };
        };
        let answer = self.google.take().and_then(|q| {
            let other = self.pick.take().and_then(|n| others(&q).nth(n));
            q.answer(other.map_or(ONCE, |c| &c.0))
        });
        self.note.clear();
        match block_on(self.account.send(&w.email, answer)) {
            Sent::Yes => {
                self.sent.push(whom(w.email.to()));
                self.written = None;
                Outcome::Done { short: "Sent.".into(), content: "The email was sent. Google has taken it; whether it arrives is not known.".into(), verified: Some(true) }
            }
            Sent::Asks(q) => {
                self.google = Some(q);
                Outcome::Again { state: "not started", short: "Google asks first.".into() }
            }
            Sent::No(p) if over(p) => {
                self.written = None;
                self.end(p, "Not sent.", "The email was not sent. ")
            }
            Sent::No(p) => {
                self.note = format!("{REFUSED} {p}");
                Outcome::Again { state: "failed", short: "Google did not take it.".into() }
            }
            Sent::Unknown | Sent::Already => {
                self.written = None;
                Outcome::Ends { short: "It is not known whether it was sent.".into(), told: LOST.into(), unsure: true, help: Help::Gmail }
            }
        }
    }

    /// The task cannot go on before the person has been to Settings.
    fn end(&self, p: Problem, short: &str, first: &str) -> Outcome {
        (self.ended)(p);
        let (why, help) = if p == Problem::SignIn { (unready(Help::SignIn), Help::SignIn) } else { (p.to_string(), Help::Settings) };
        Outcome::Ends { short: short.into(), told: format!("{first}{why}"), unsure: false, help }
    }

    /// What became of this task's emails, for the person only.
    pub fn told(&self) -> String {
        let mut t: String = self.sent.iter().map(|w| format!("The email to {w} was sent. ")).collect();
        t += match (self.sent.is_empty(), self.drafts) {
            (false, false) => "If the address is wrong, a notice comes back to your Gmail inbox.",
            (false, true) => "Another one is in your Gmail drafts and was not sent.",
            (true, true) => "The email is in your Gmail drafts. Nothing was sent.",
            (true, false) => "",
        };
        t
    }

    /// What is left undone if the task ends now.
    pub fn open(&self) -> Option<&'static str> {
        self.written.as_ref().map(|_| NOT_YET)
    }
}

const REFUSED: &str = "Google did not take it, so nothing was sent.";

/// Only Settings can help, so the task cannot go on.
fn over(p: Problem) -> bool {
    matches!(p, Problem::SignIn | Problem::Codes | Problem::NoPermission | Problem::NotAgent | Problem::NotSwitchedOn)
}

/// Google's choices besides "once" and "no".
fn others(q: &Question) -> impl Iterator<Item = &(String, String)> {
    q.choices.iter().filter(|c| c.0 != ONCE && c.0 != NO)
}

/// The people an email went to, for the person.
fn whom(to: &[Person]) -> String {
    let name = |p: &Person| if p.name.trim().is_empty() { p.address.clone() } else { named(&p.name, 60) };
    match to {
        [a] => name(a),
        [a, b] => format!("{} and {}", name(a), name(b)),
        [a, rest @ ..] => format!("{} and {} others", name(a), rest.len()),
        [] => String::new(),
    }
}

fn key(name: &str) -> String {
    words(name).join(" ")
}

/// A person for the model: never an address from the contacts, also where it stands in place of a name.
fn for_model(p: &Person) -> String {
    match p.name.trim() {
        "" => "the address the person gave".into(),
        n if n.contains('@') => "a contact without a name".into(),
        n => n.into(),
    }
}

fn order(call: &ToolCall, around: &Around) -> Result<Order, String> {
    let args = call.args.as_ref().map_err(|e| e.clone())?;
    let list = |k: &str| -> Result<Vec<String>, String> {
        let wrong = || format!("\"{k}\" must be a list of texts.");
        match &args[k] {
            Value::Null => Ok(vec![]),
            Value::Array(a) => a.iter().map(|v| v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(wrong)).collect(),
            _ => Err(wrong()),
        }
    };
    let text = |k: &str| args[k].as_str().filter(|s| !s.trim().is_empty()).map(String::from).ok_or(format!("\"{k}\" is missing."));
    let draft = match &args["draft"] {
        Value::Null => false,
        v => v.as_bool().ok_or("\"draft\" must be true or false.")?,
    };
    let (to, cc) = (list("to")?, list("cc")?);
    if to.is_empty() {
        return Err("\"to\" is empty. If you do not know who it is for, use ask_person.".into());
    }
    for n in to.iter().chain(&cc) {
        if n.contains('@') {
            rules::own_address(around.heard, n).ok_or(NO_ADDRESS)?;
        } else if key(n).is_empty() || n.chars().count() > 100 {
            return Err("Give each person by their name.".into());
        }
    }
    let files = list("files")?.iter().map(|f| (around.file)(f)).collect::<Result<Vec<_>, _>>()?;
    Ok(Order { to, cc, subject: text("subject")?, text: text("text")?, files, draft })
}

/// The files as they are now. Their sizes are looked at first, so that a huge one is not read.
fn read(paths: &[PathBuf]) -> Result<Vec<File>, String> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let gone = |p: &PathBuf| format!("The file {} cannot be read any more. Look for it again and write the email again.", name(p));
    let sizes = paths.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).map_err(|_| gone(p))).collect::<Result<Vec<_>, _>>()?;
    if sizes.iter().sum::<u64>() > MAX_FILES as u64 {
        return Err("The files are larger than 18 MB together, which is too much for an email.".into());
    }
    paths.iter().map(|p| Ok(File { name: name(p), bytes: std::fs::read(p).map_err(|_| gone(p))? })).collect()
}
