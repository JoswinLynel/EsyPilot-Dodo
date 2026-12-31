//! The task engine (Milestone 4 plan, section 5): one task at a time, from the request to its end. It asks a `Brain`
//! what to do, lets `Hands` do it, saves every change of state before the next action, keeps the limits (D-043), and
//! obeys Stop, Pause and the person's answers. It knows neither the provider (`mind`) nor the automation (`tools`).
//! The panel starts tasks (`panel::task_start`), and so do the test modes.
pub mod email;
mod live;
pub mod mind;
pub mod quick;
mod rules;
pub mod show;
pub mod standin;
pub mod tools;
pub mod trial;
pub use live::{behind as behind_test, on_the_way as on_the_way_test, run as tools_test};
#[cfg(test)]
mod email_tests;
#[cfg(test)]
mod email_trial;
#[cfg(test)]
mod tests;

use crate::gateway::{self, ToolCall, ToolResult, Usage};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Understanding,
    Planning,
    Question,
    Acting,
    Approval,
    Checking,
    Paused,
    Done,
    Failed,
    Cancelled,
    /// EsyPilot closed during it. No running task gets here: `recover` writes it.
    Interrupted,
}

impl State {
    /// As saved.
    pub fn name(self) -> &'static str {
        match self {
            State::Understanding => "understanding",
            State::Planning => "planning",
            State::Question => "question",
            State::Acting => "acting",
            State::Approval => "approval",
            State::Checking => "checking",
            State::Paused => "paused",
            State::Done => "done",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
            State::Interrupted => "interrupted",
        }
    }

    pub fn ended(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled | State::Interrupted)
    }

    /// EsyPilot is waiting for the person, which is not counted as work.
    fn waits(self) -> bool {
        matches!(self, State::Question | State::Approval | State::Paused)
    }
}

/// One answer from the model. No call at all means it has finished and `text` is what it says.
pub struct Answer {
    pub text: String,
    pub calls: Vec<ToolCall>,
}

pub trait Brain: Send {
    /// Sends the results of the last calls (none the first time) and waits for the next answer. Returns early when
    /// `stop` turns true. The tokens count even when the answer is an error.
    fn next(&mut self, results: Vec<ToolResult>, stop: watch::Receiver<bool>) -> (Result<Answer, gateway::Error>, Usage);
}

/// What the person is asked before a step or in a pause. A yes covers exactly this card. All but `kept` is never saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub title: String,
    /// Names and values: what the window holds now, or a text before and after.
    pub holds: Vec<(String, String)>,
    pub why: String,
    /// The program file or folder a permission is for, because an app chooses its own name.
    pub path: String,
    /// The words on the buttons. No `no`: there is only one button.
    pub yes: String,
    pub no: String,
    /// The card in short, for the 30 days: no window text (D-049).
    pub kept: String,
    /// A permission: yes counts for this task, and "always" is offered.
    pub permission: bool,
    /// Stands for everything filled in, ticked and selected in the window, also what `shown` has no room for.
    #[serde(skip)]
    pub stamp: u64,
    /// A pause that only the person can end, unlike one they asked for.
    pub needs_you: bool,
    /// Said above the rest, such as why the same card is back.
    pub note: String,
    /// The email this card is about, as it goes out.
    pub mail: Option<Letter>,
    /// Other answers, each with a line below it: people to choose from, or more buttons.
    pub picks: Vec<(String, String)>,
}

/// An email for the card. People as name and address; an address that was typed has no name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Letter {
    pub from: String,
    pub to: Vec<(String, String)>,
    pub cc: Vec<(String, String)>,
    pub subject: String,
    pub text: String,
    /// Name and size in bytes.
    pub files: Vec<(String, u64)>,
}

impl Letter {
    fn text(&self) -> Vec<String> {
        let all = |p: &[(String, String)]| p.iter().map(|(n, a)| if n.is_empty() { a.clone() } else { format!("{n}, {a}") }).collect::<Vec<_>>().join("; ");
        let mut t = vec![format!("From: {}", self.from), format!("To: {}", all(&self.to))];
        if !self.cc.is_empty() {
            t.push(format!("Copy: {}", all(&self.cc)));
        }
        t.push(format!("Subject: {}", self.subject));
        t.extend(self.files.iter().map(|(n, size)| format!("File: {n}, {size} bytes")));
        t.push(self.text.clone());
        t
    }
}

impl Card {
    fn pause(title: impl Into<String>, why: impl Into<String>, yes: impl Into<String>) -> Self {
        Card { title: title.into(), why: why.into(), yes: yes.into(), ..Card::default() }
    }

    /// Says that `holds` was read just now, if there is any. The panel offers scrolling with the same words.
    fn read_now(mut self) -> Self {
        if !self.holds.is_empty() {
            self.why = format!("Read from the window just now. {}", self.why);
        }
        self
    }

    /// All of it as plain text, for a screen reader's announcement and the tests.
    pub fn text(&self) -> String {
        let holds = self.holds.iter().map(|(n, t)| format!("{n}: {t}"));
        let picks = self.picks.iter().map(|(a, b)| if b.is_empty() { a.clone() } else { format!("{a}, {b}") });
        [self.title.clone(), self.note.clone(), self.path.clone()].into_iter().chain(self.mail.iter().flat_map(Letter::text)).chain(holds).chain([self.why.clone()]).chain(picks)
            .filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
    }
}

/// What the panel offers with the reason why a task ended.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Help {
    /// Settings, to connect Gmail for the first time.
    Connect,
    /// Settings, to sign in to Gmail again.
    SignIn,
    /// Settings, for another problem with Gmail.
    Settings,
    /// Gmail itself: only there can the person see what happened.
    Gmail,
}

/// What `Hands` makes of a call before anything is done. `Go` holds the step in short, which is saved.
pub enum Check {
    Go(String),
    Ask(Card),
    /// A question only the person can answer, with `picks` or in words. It approves nothing.
    Choose(Card),
    Refuse(String),
    /// The task cannot go on without something only the person can do.
    Ends { told: String, help: Help },
}

/// What an answer to a card means for the step it was about.
pub enum Meant {
    /// The step may be done, as the card said.
    Yes,
    No,
    /// Something is settled now: look at the step again.
    Again,
    /// The step is not done, and the model is told this.
    Words(String),
}

/// `short` is saved for 30 days, so it is EsyPilot's own words and never a window's text (D-049). `content` goes to the
/// model only.
pub enum Outcome {
    /// `verified`: whether the effect was seen in the app; None if the step shows nothing about it either way.
    Done { short: String, content: String, verified: Option<bool> },
    /// Something new showed, but not what the model had said would show that it worked. `news`: the new texts.
    Unclear { content: String, news: Vec<String> },
    Failed { short: String, content: String },
    /// The person used the keyboard or mouse, or another window came forward, so the step stopped part-way (D-033).
    Touched { short: String },
    /// Windows did not let this app's window come forward, so nothing was done (D-042).
    Behind { app: String },
    /// A part of it is over, and the call has to be looked at again. A yes given before does not count any more.
    /// `state`: as saved for this part.
    Again { state: &'static str, short: String },
    /// The task cannot go on, or must not. `told`: why, in EsyPilot's own words. `unsure`: nobody knows whether it was done.
    Ends { short: String, told: String, unsure: bool, help: Help },
}

/// The last step that shows whether the task was done.
struct Last {
    /// What the person is told if it stays open.
    open: String,
    done: bool,
    /// It was done, but nothing in the app showed that it worked.
    unsure: bool,
    news: Vec<String>,
}

impl Last {
    fn not(open: String) -> Self {
        Last { open, done: false, unsure: false, news: vec![] }
    }

    fn unsure(what: &str, news: Vec<String>) -> Self {
        Last { unsure: true, news, ..Last::not(format!("Not confirmed: {what}")) }
    }
}

pub trait Hands: Send {
    fn check(&mut self, call: &ToolCall) -> Check;
    /// The person's own words: the request, and each answer they give.
    fn heard(&mut self, _words: &str) {}
    /// The person gave the permission `check` asked for, for this task or always.
    fn allow(&mut self, call: &ToolCall, always: bool);
    /// Does one action; `yes` is the card the person approved for it. Calls `checking` once the action is handed over and
    /// only the reading back is left.
    fn act(&mut self, call: &ToolCall, yes: Option<&Card>, checking: &mut dyn FnMut()) -> Outcome;
    /// The person's answer to the card `check` gave for this call, permissions excepted.
    fn meant(&mut self, _call: &ToolCall, said: &Said) -> Meant {
        if matches!(said, Said::No) { Meant::No } else { Meant::Yes }
    }
    /// What would be left undone if the task ended now, such as an email that was written and not sent.
    fn open(&self) -> Option<&'static str> {
        None
    }
    /// What the person must hear however the task ends, such as that an email went out, in EsyPilot's own words. True if
    /// nothing else was done, so that the model has nothing to add. It is not saved.
    fn told(&self) -> (String, bool) {
        (String::new(), false)
    }
    /// The app the last checked call is about, by the name people know.
    fn place(&self) -> String {
        String::new()
    }
}

/// What one allowance holds (D-043). Compared between requests and steps, so the last one can go over a little.
#[derive(Clone, Copy)]
pub struct Limits {
    pub sent: u64,
    pub received: u64,
    pub steps: u32,
    pub work: Duration,
}

pub const LIMITS: Limits = Limits { sent: 300_000, received: 20_000, steps: 40, work: Duration::from_secs(600) };

pub enum Said {
    Words(String),
    Yes,
    /// Yes to a permission, also for later tasks.
    Always,
    No,
    /// One of the card's `picks`.
    Pick(usize),
}

/// A line of the panel's step trail. `state` as saved in `task_step`, or "said no".
#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub what: String,
    pub state: String,
    /// How often in a row it did not work.
    pub failed: u32,
}

/// What the person can be shown. It lives in memory only; `note` can hold the model's words.
#[derive(Clone, Debug)]
pub struct View {
    pub state: State,
    pub request: String,
    /// It was spoken, not typed.
    pub heard: bool,
    pub note: String,
    /// `Hands::told`, once the task has ended.
    pub told: String,
    /// What the model says is still to do.
    pub plan: Vec<String>,
    /// What really was done, the same step repeated on one line.
    pub steps: Vec<Line>,
    /// The app in use.
    pub place: String,
    /// The card or pause that waits for an answer.
    pub ask: Option<Card>,
    /// It ended with a step that was done but not confirmed.
    pub unsure: bool,
    /// It ended because of the provider.
    pub problem: Option<gateway::Kind>,
    pub help: Option<Help>,
    /// Work until the present state began, and when that was.
    work: Duration,
    since: Instant,
    /// When EsyPilot closed during it.
    closed_ms: Option<i64>,
    /// Counts the questions and cards. An answer names the one it belongs to.
    pub card: u64,
    /// The card is a permission, so `Said::Always` fits it too.
    pub permission: bool,
}

#[derive(Default)]
struct Signals {
    stop: bool,
    pause: bool,
    /// The answer, and the card it belongs to.
    said: Option<(u64, Said)>,
}

/// The person's side of a running task: what it shows, and Stop, Pause and answers.
pub struct Control {
    view: Mutex<View>,
    signals: Mutex<Signals>, // where both are needed, lock `view` first
    changed: Condvar,
    stop: watch::Sender<bool>,
}

impl Control {
    fn new(request: &str, heard: bool) -> Self {
        Control {
            view: Mutex::new(View {
                state: State::Understanding, request: request.into(), heard, note: String::new(), told: String::new(), plan: vec![], steps: vec![], place: String::new(), ask: None, unsure: false,
                problem: None, help: None, work: Duration::ZERO, since: Instant::now(), closed_ms: None, card: 0, permission: false,
            }),
            signals: Mutex::default(),
            changed: Condvar::new(),
            stop: watch::channel(false).0,
        }
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    /// For the panel. `work_ms` and `here_ms` (time in this state) count up to now.
    pub fn json(&self) -> serde_json::Value {
        let v = self.view();
        let (stopping, pausing) = { let s = self.signals.lock().unwrap(); (s.stop, s.pause) };
        let here = v.since.elapsed();
        // An email that Google has cannot be stopped any more, so the panel does not offer it.
        let sending = matches!(v.state, State::Acting | State::Checking) && v.steps.last().is_some_and(|l| l.what == tools::SEND);
        let work = v.work + if v.state.waits() || v.state.ended() { Duration::ZERO } else { here };
        serde_json::json!({
            "state": v.state.name(), "request": v.request, "heard": v.heard, "note": v.note, "told": v.told, "plan": v.plan, "steps": v.steps, "place": v.place, "ask": v.ask, "unsure": v.unsure,
            "problem": v.problem, "help": v.help, "sending": sending, "work_ms": work.as_millis() as u64, "here_ms": here.as_millis() as u64, "closed_ms": v.closed_ms, "card": v.card,
            "stopping": stopping && !v.state.ended(), "pausing": pausing && !v.state.waits() && !v.state.ended(),
        })
    }

    /// No further step starts, and the request to the provider is dropped. An action already handed over finishes.
    pub fn stop(&self) {
        self.signals.lock().unwrap().stop = true;
        self.stop.send_replace(true);
        self.changed.notify_all();
        changed();
    }

    /// Stops before the next step.
    pub fn pause(&self) {
        self.signals.lock().unwrap().pause = true;
        changed();
    }

    /// Answers a question (words), a card (yes or no) or a pause (yes: continue). False if that card is no longer the one
    /// on screen or the answer does not fit it, so a late click never approves something else.
    pub fn answer(&self, card: u64, said: Said) -> bool {
        let v = self.view.lock().unwrap();
        let fits = matches!((v.state, &said), (State::Question, Said::Words(_)) | (State::Approval, Said::Yes | Said::No) | (State::Paused, Said::Yes))
            || (v.permission && matches!((v.state, &said), (State::Approval, Said::Always)))
            // An email can be answered with a wish to change it. Words never send it.
            || v.ask.as_ref().is_some_and(|a| match (v.state, &said) {
                (State::Question | State::Approval, Said::Pick(n)) => *n < a.picks.len(),
                (State::Approval, Said::Words(_)) => a.mail.is_some(),
                _ => false,
            });
        if !fits || v.card != card {
            return false;
        }
        self.signals.lock().unwrap().said = Some((card, said));
        self.changed.notify_all();
        true
    }

    pub fn stopped(&self) -> bool {
        self.signals.lock().unwrap().stop
    }
}

static CURRENT: Mutex<Option<Arc<Control>>> = Mutex::new(None);
/// The task the panel shows: the running one, or the last one until the person has seen its end.
static SHOWN: Mutex<Option<Arc<Control>>> = Mutex::new(None);
static ON_CHANGE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// `f` runs after every change of what `shown` gives. It may ask for it: nothing is locked then.
pub fn on_change(f: impl Fn() + Send + Sync + 'static) {
    let _ = ON_CHANGE.set(Box::new(f));
}

fn changed() {
    if let Some(f) = ON_CHANGE.get() {
        f();
    }
}

pub fn shown() -> Option<Arc<Control>> {
    SHOWN.lock().unwrap().clone()
}

pub fn running() -> bool {
    CURRENT.lock().unwrap().is_some()
}

/// The person has seen how the last task ended.
pub fn dismiss() {
    SHOWN.lock().unwrap().take_if(|c| c.view().state.ended());
    changed();
}

/// The person has stopped the running task, and it has not ended yet.
pub fn stopping() -> bool {
    CURRENT.lock().unwrap().as_ref().is_some_and(|c| c.stopped())
}

/// Turns true when the running task is stopped.
fn stop_signal() -> watch::Receiver<bool> {
    CURRENT.lock().unwrap().as_ref().map_or_else(|| watch::channel(false).1, |c| c.stop.subscribe())
}

/// Stops the running task. False if there is none.
pub fn stop_current() -> bool {
    let current = CURRENT.lock().unwrap().clone();
    current.map(|c| c.stop()).is_some()
}

/// Starts a task on its own thread. None if one is running, or if it could not be saved: a task that is not saved is not
/// started.
pub fn start(db: Arc<Mutex<Connection>>, request: &str, heard: bool, mut brain: Box<dyn Brain>, mut hands: Box<dyn Hands>, limits: Limits) -> Option<Arc<Control>> {
    let mut current = CURRENT.lock().unwrap();
    if current.is_some() {
        return None;
    }
    let id = {
        let db = db.lock().unwrap();
        prune(&db).unwrap_or_else(|e| warn!("old tasks could not be deleted: {e}"));
        create(&db, request).map_err(|e| warn!("the task could not be saved, so it was not started: {e}")).ok()?
    };
    hands.heard(request);
    let c = Arc::new(Control::new(request, heard));
    *current = Some(c.clone());
    drop(current);
    *SHOWN.lock().unwrap() = Some(c.clone());
    let control = c.clone();
    std::thread::spawn(move || {
        let mut t = Task { db, id, c, limits, allowances: 1, used: Usage::default(), steps: 0, work: Duration::ZERO, since: Instant::now(), last: None, failures: HashMap::new() };
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.run(&mut *brain, &mut *hands)));
        let end = match ran {
            Ok(end) => end,
            Err(_) => End::failed("Something went wrong inside EsyPilot, so it stopped."), // the log has it
        };
        // First, so that whoever sees the end can start the next task. If the end cannot be saved, the next start of
        // EsyPilot marks the task interrupted.
        CURRENT.lock().unwrap().take();
        let (told, all) = hands.told();
        let shown = if all && end.state == State::Done { "" } else { &end.shown };
        {
            let mut v = t.c.view.lock().unwrap();
            (v.unsure, v.problem, v.help, v.told) = (end.unsure, end.problem, end.help, told);
        }
        if t.to(end.state, shown, &end.kept, None).is_err() {
            t.show(State::Failed, "EsyPilot could not save the task, so it stopped.", None);
        }
        info!("task {id}: {} after {} steps, {} s of work, tokens {:?}", end.state.name(), t.steps, t.work.as_secs(), t.used);
    });
    Some(control)
}

/// How a task ends: what the person reads, and what is saved (never the model's words).
struct End {
    state: State,
    shown: String,
    kept: String,
    unsure: bool,
    problem: Option<gateway::Kind>,
    help: Option<Help>,
}

impl End {
    fn new(state: State, shown: impl Into<String>, kept: impl Into<String>) -> Self {
        End { state, shown: shown.into(), kept: kept.into(), unsure: false, problem: None, help: None }
    }

    fn failed(why: &str) -> Self {
        End::new(State::Failed, why, why)
    }

    fn stopped() -> Self {
        End::new(State::Cancelled, "Stopped.", "")
    }
}

/// Saved when the model itself says so.
const NOT_DONE: &str = "What was asked was not done.";

struct Task {
    db: Arc<Mutex<Connection>>,
    id: i64,
    c: Arc<Control>,
    limits: Limits,
    allowances: u32,
    used: Usage,
    steps: u32,
    work: Duration,
    /// When the present state began.
    since: Instant,
    /// The last step, and whether it was confirmed in the app.
    last: Option<Last>,
    /// How often each step has failed in a row.
    failures: HashMap<String, u32>,
}

impl Task {
    fn run(&mut self, brain: &mut dyn Brain, hands: &mut dyn Hands) -> End {
        let mut results = Vec::new();
        let mut state = State::Understanding;
        loop {
            match self.round(brain, hands, results, state) {
                Ok(r) => results = r,
                Err(end) => return end,
            }
            state = State::Planning;
        }
    }

    /// One request and the calls it answers with.
    fn round(&mut self, brain: &mut dyn Brain, hands: &mut dyn Hands, results: Vec<ToolResult>, state: State) -> Result<Vec<ToolResult>, End> {
        self.gate()?;
        self.to(state, "", "", None)?;
        let (answer, u) = brain.next(results, self.c.stop.subscribe());
        self.used.input += u.input;
        self.used.output += u.output;
        self.used.cache_read += u.cache_read;
        self.used.cache_write += u.cache_write;
        if self.c.stopped() {
            return Err(End::stopped());
        }
        let answer = answer.map_err(|e| End { problem: Some(e.kind), ..End::failed(&e.to_string()) })?;
        if answer.calls.is_empty() {
            return Err(self.finish(hands.open(), answer.text, None, true));
        }
        // One call at a time, in order. After one that did not work the rest are not done: they were chosen before that.
        let mut broken = false;
        let mut results = Vec::new();
        for call in answer.calls {
            let r = if broken { Err("Not done, because the step before it did not succeed.".into()) } else { self.call(hands, &call)? };
            broken |= r.is_err();
            let is_error = r.is_err();
            results.push(ToolResult { call_id: call.id, name: call.name, content: r.unwrap_or_else(|e| e), is_error });
        }
        Ok(results)
    }

    /// What the model gets back: `Err` for a call that did not work, which it can react to. The outer `Err` ends the task.
    fn call(&mut self, hands: &mut dyn Hands, call: &ToolCall) -> Result<Result<String, String>, End> {
        if self.c.stopped() {
            return Err(End::stopped());
        }
        let Ok(args) = &call.args else { return Ok(Err("The arguments were not a JSON object.".into())) };
        let words = |k: &str| args[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        Ok(match call.name.as_str() {
            "update_plan" => match args["steps"].as_array() {
                Some(s) => {
                    self.c.view.lock().unwrap().plan = s.iter().filter_map(|x| x.as_str()).map(String::from).collect();
                    changed();
                    Ok("The person sees the new plan.".into())
                }
                None => Err("\"steps\" must be a list of texts.".into()),
            },
            "ask_person" => match words("question") {
                Some(q) => match self.wait(State::Question, &q, "", None)? {
                    Said::Words(w) => {
                        hands.heard(&w);
                        Ok(w)
                    }
                    _ => Err("The person did not answer.".into()), // `Control::answer` lets only words through
                },
                None => Err("\"question\" is missing.".into()),
            },
            "finish" => return Err(self.finish(hands.open(), words("summary").unwrap_or_default(), words("seen"), args["done"].as_bool().unwrap_or(true))),
            _ => return self.step(hands, call),
        })
    }

    fn step(&mut self, hands: &mut dyn Hands, call: &ToolCall) -> Result<Result<String, String>, End> {
        // A yes covers exactly what the card said: if the check now says something else, EsyPilot asks again.
        let mut approved: Option<Card> = None;
        loop {
            self.gate()?;
            let check = hands.check(call);
            let place = hands.place();
            if !place.is_empty() {
                self.c.view.lock().unwrap().place = place;
            }
            let (what, yes) = match check {
                Check::Go(what) => (what, None),
                Check::Ask(card) if approved.as_ref() == Some(&card) => (card.kept.clone(), Some(card)),
                Check::Choose(card) => {
                    self.c.view.lock().unwrap().permission = false;
                    let said = self.wait(State::Question, &card.text(), "", Some(card.clone()))?;
                    self.save(|db, id, now| db.execute("INSERT INTO task_approval (task, what, yes, at_ms) VALUES (?1, ?2, 1, ?3)", params![id, card.kept, now]))?;
                    hands.meant(call, &said);
                    continue;
                }
                Check::Ask(card) => {
                    self.c.view.lock().unwrap().permission = card.permission;
                    let said = self.wait(State::Approval, &card.text(), "", Some(card.clone()))?;
                    let meant = match said {
                        Said::Yes | Said::Always if card.permission => Meant::Yes,
                        _ => hands.meant(call, &said),
                    };
                    let yes = matches!(meant, Meant::Yes);
                    self.save(|db, id, now| db.execute("INSERT INTO task_approval (task, what, yes, at_ms) VALUES (?1, ?2, ?3, ?4)", params![id, card.kept, yes, now]))?;
                    match meant {
                        Meant::Again => continue,
                        Meant::Words(w) => return Ok(Err(w)),
                        Meant::Yes | Meant::No => {}
                    }
                    if !yes {
                        self.c.view.lock().unwrap().steps.push(Line { what: card.kept.clone(), state: "said no".into(), failed: 0 });
                        self.last = Some(Last::not(format!("Not done, because you said no: {}", card.kept)));
                        return self.failed(card.kept, "The person said no. Do not try to reach the same thing another way.".into());
                    }
                    if card.permission {
                        hands.allow(call, matches!(said, Said::Always));
                    } else {
                        approved = Some(card);
                    }
                    continue;
                }
                Check::Ends { told, help } => return Err(End { help: Some(help), ..End::failed(&told) }),
                Check::Refuse(why) => return self.failed(format!("{} {}", call.name, call.args.as_ref().map(|a| a.to_string()).unwrap_or_default()), why),
            };
            self.steps += 1;
            let n = self.steps;
            self.save(|db, id, now| db.execute("INSERT INTO task_step (task, n, what, state, result, started_ms) VALUES (?1, ?2, ?3, 'acting', '', ?4)", params![id, n, what, now]))?;
            {
                let mut v = self.c.view.lock().unwrap();
                match v.steps.last_mut().filter(|l| l.what == what && l.state != "said no" && l.state != "not confirmed") {
                    Some(l) => l.state = "acting".into(),
                    None => v.steps.push(Line { what: what.clone(), state: "acting".into(), failed: 0 }),
                }
            }
            self.to(State::Acting, &what, "", None)?;
            if self.c.stopped() {
                // Stopped while the step was being saved: it is not started.
                self.step_ended(n, "not started", "")?;
                return Err(End::stopped());
            }
            let mut saved = Ok(());
            let outcome = hands.act(call, yes.as_ref(), &mut || saved = self.to(State::Checking, &what, "", None));
            let (state, short) = match &outcome {
                Outcome::Done { short, verified: Some(false), .. } => ("not confirmed", short.clone()),
                Outcome::Done { short, .. } => ("done", short.clone()),
                Outcome::Unclear { .. } => ("not confirmed", "Done, but not confirmed.".into()),
                Outcome::Failed { short, .. } => ("failed", short.clone()),
                Outcome::Touched { short } => ("stopped", short.clone()),
                Outcome::Behind { app } => ("not started", format!("{app} was behind another window.")),
                Outcome::Again { state, short } => (*state, short.clone()),
                Outcome::Ends { short, unsure, .. } => (if *unsure { "unknown" } else { "failed" }, short.clone()),
            };
            self.step_ended(n, state, &short)?;
            saved?;
            match outcome {
                Outcome::Done { content, verified, .. } => {
                    if let Some(v) = verified {
                        self.last = Some(Last { done: v, ..Last::unsure(&what, vec![]) });
                    }
                    self.failures.remove(&what);
                    return Ok(Ok(if verified == Some(false) { format!("{content}\nEsyPilot could not confirm in the app that this worked.") } else { content }));
                }
                Outcome::Unclear { content, news } => {
                    self.last = Some(Last::unsure(&what, news));
                    self.failures.remove(&what);
                    return Ok(Ok(format!("{content}\nEsyPilot could not confirm in the app that this worked. If one of these new texts shows that it did, give that text to finish as \"seen\".")));
                }
                Outcome::Failed { content, .. } => {
                    self.last = Some(Last::not(format!("Not confirmed: {what}")));
                    return self.failed(what, content);
                }
                Outcome::Touched { .. } => {
                    self.last = Some(Last::not(format!("Not confirmed: {what}")));
                    self.pause(Card::pause(short, "So EsyPilot let go at once. This step may be half done. EsyPilot looks at the window again before it goes on.", "Continue"))?;
                    return Ok(Err("The person used the keyboard or mouse, or another window came forward, so this step stopped part-way. Look at the window again before going on.".into()));
                }
                // The click on the button gives EsyPilot the right to bring the window forward. Then the same step again,
                // checked again; nothing had been done.
                Outcome::Behind { app } => {
                    let card = Card::pause(format!("{app} is behind another window"), "EsyPilot types only into the window in front.", format!("Bring {app} forward"));
                    self.pause(Card { needs_you: true, ..card })?;
                }
                Outcome::Again { .. } => approved = None,
                Outcome::Ends { told, unsure, help, .. } => return Err(End { unsure, help: Some(help), ..End::failed(&told) }),
            }
        }
    }

    /// A step that did not work, for the model to react to. The second time in a row the person decides whether to go on.
    fn failed(&mut self, what: String, why: String) -> Result<Result<String, String>, End> {
        let n = self.failures.entry(what).or_insert(0);
        *n += 1;
        if *n >= 2 {
            *n = 0;
            self.pause(Card::pause("The same step did not work twice", "You can do this step yourself and then let EsyPilot go on.", "Continue"))?;
        }
        Ok(Err(why))
    }

    /// "Done" only if the last step was confirmed in the app, or if nothing had to be done. A text the model names now
    /// confirms it only if it really was new after that step, and the person is shown which text it was (D-056).
    /// `done`: false if the model says that what was asked is not done. It is believed in that direction only.
    /// `open`: what the tools know to be undone, whatever was confirmed after it.
    fn finish(&self, open: Option<&str>, text: String, seen: Option<String>, done: bool) -> End {
        let open = open.map(|o| Last::not(o.into()));
        match open.as_ref().or(self.last.as_ref()) {
            Some(l) if !l.done => {
                if let Some(s) = seen.and_then(|s| l.news.iter().find(|n| n.trim() == s)) {
                    let shown = format!("{text}\nThe app then showed: {s}");
                    return if done { End::new(State::Done, shown.trim(), "") } else { End::new(State::Failed, shown.trim(), NOT_DONE) };
                }
                let kept = l.open.clone();
                End { unsure: l.unsure, ..End::new(State::Failed, if text.is_empty() { kept.clone() } else { format!("{text}\n{kept}") }, kept) }
            }
            None if text.trim().is_empty() => End::failed("The model gave no answer."),
            _ if !done => End::new(State::Failed, if text.is_empty() { NOT_DONE.into() } else { text }, NOT_DONE),
            _ => End::new(State::Done, text, ""),
        }
    }

    /// Before every request and every step: Stop, then Pause, then the limits.
    fn gate(&mut self) -> Result<(), End> {
        loop {
            if self.c.stopped() {
                return Err(End::stopped());
            }
            if std::mem::take(&mut self.c.signals.lock().unwrap().pause) {
                self.pause(Card::pause("", "", "Continue"))?;
            } else if let Some((limit, more)) = self.over() {
                self.pause(Card::pause(format!("This task has reached its limit of {limit}"), format!("Going on allows {more} more and uses more of your AI credits."), "Go on"))?;
                self.allowances += 1;
            } else {
                return Ok(());
            }
        }
    }

    /// The limit that is reached, and what one more allowance adds.
    fn over(&self) -> Option<(String, String)> {
        let (l, n) = (&self.limits, self.allowances);
        let work = self.work + self.working();
        let minutes = l.work.as_secs() / 60;
        let thousands = |n: u64| format!("{},{:03} tokens", n / 1000, n % 1000);
        if self.steps >= l.steps * n {
            Some((format!("{} steps", l.steps * n), l.steps.to_string()))
        } else if work >= l.work * n {
            Some((format!("{} minutes of working time", minutes * n as u64), format!("{minutes} minutes")))
        } else if self.used.input >= l.sent * n as u64 {
            Some((format!("{} sent", thousands(l.sent * n as u64)), thousands(l.sent)))
        } else if self.used.output >= l.received * n as u64 {
            Some((format!("{} received", thousands(l.received * n as u64)), thousands(l.received)))
        } else {
            None
        }
    }

    /// Work done in the present state so far.
    fn working(&self) -> Duration {
        if self.c.view.lock().unwrap().state.waits() { Duration::ZERO } else { self.since.elapsed() }
    }

    fn pause(&mut self, card: Card) -> Result<(), End> {
        let kept = if card.title.is_empty() { "Paused.".into() } else { format!("{}.", card.title) };
        self.wait(State::Paused, &if card.title.is_empty() { kept.clone() } else { card.text() }, &kept, Some(card)).map(|_| ())
    }

    /// Shows a question, a card or a pause and waits for its answer. Stop ends the task from here too. It never answers
    /// itself by waiting.
    fn wait(&mut self, state: State, shown: &str, kept: &str, ask: Option<Card>) -> Result<Said, End> {
        self.to(state, shown, kept, ask)?;
        let card = self.c.view.lock().unwrap().card;
        let mut s = self.c.signals.lock().unwrap();
        loop {
            if s.stop {
                return Err(End::stopped());
            }
            if let Some((_, said)) = s.said.take_if(|(c, _)| *c == card) {
                if state == State::Paused {
                    s.pause = false; // a second press of Pause while it was paused already
                }
                return Ok(said);
            }
            s = self.c.changed.wait(s).unwrap();
        }
    }

    /// Saves the new state, then shows it.
    fn to(&mut self, state: State, shown: &str, kept: &str, ask: Option<Card>) -> Result<(), End> {
        self.work += self.working();
        self.since = Instant::now();
        let (used, steps, work, allowances) = (self.used, self.steps, self.work.as_millis() as i64, self.allowances);
        self.save(|db, id, now| {
            db.execute(
                "UPDATE task SET state = ?2, detail = ?3, changed_ms = ?4, sent = ?5, received = ?6, steps = ?7, work_ms = ?8, allowances = ?9 WHERE id = ?1",
                params![id, state.name(), kept, now, used.input as i64, used.output as i64, steps, work, allowances],
            )?;
            db.execute("INSERT INTO task_change (task, state, at_ms) VALUES (?1, ?2, ?3)", params![id, state.name(), now])
        })?;
        self.show(state, shown, ask);
        Ok(())
    }

    fn show(&self, state: State, note: &str, ask: Option<Card>) {
        {
            let mut v = self.c.view.lock().unwrap();
            v.card += state.waits() as u64;
            v.state = state;
            v.note = note.into();
            v.ask = ask;
            (v.work, v.since) = (self.work, self.since);
        }
        changed();
    }

    fn step_ended(&self, n: u32, state: &str, result: &str) -> Result<(), End> {
        let mut v = self.c.view.lock().unwrap();
        // The same step can have failed before with a look at the window in between.
        let before = v.steps.iter().filter(|l| v.steps.last().is_some_and(|x| x.what == l.what)).map(|l| l.failed).max().unwrap_or(0);
        if let Some(l) = v.steps.last_mut() {
            l.failed = if state == "failed" { before + 1 } else { 0 };
            l.state = state.into();
        }
        drop(v);
        self.save(|db, id, now| db.execute("UPDATE task_step SET state = ?3, result = ?4, ended_ms = ?5 WHERE task = ?1 AND n = ?2", params![id, n, state, result, now]))
    }

    /// All or nothing, and on the disk when it returns. A task that cannot be saved ends, before its next action.
    fn save(&self, f: impl FnOnce(&Connection, i64, i64) -> rusqlite::Result<usize>) -> Result<(), End> {
        let db = self.db.lock().unwrap();
        let r = db.unchecked_transaction().and_then(|tx| {
            f(&tx, self.id, now_ms())?;
            tx.commit()
        });
        r.map_err(|e| {
            warn!("task {}: could not be saved: {e}", self.id);
            End::failed("EsyPilot could not save the task, so it stopped.")
        })
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn create(db: &Connection, request: &str) -> rusqlite::Result<i64> {
    let now = now_ms();
    db.execute("INSERT INTO task (request, state, started_ms, changed_ms) VALUES (?1, 'understanding', ?2, ?2)", params![request, now])?;
    Ok(db.last_insert_rowid())
}

const UNFINISHED: &str = "state NOT IN ('done', 'failed', 'cancelled', 'interrupted')";

/// At start, once it is certain that no other EsyPilot is running: tasks a crash, a power cut or Quit left unfinished are
/// marked interrupted and never continued. Returns how many.
pub fn recover(db: &Connection) -> rusqlite::Result<usize> {
    let tx = db.unchecked_transaction()?;
    let now = now_ms();
    tx.execute(&format!("INSERT INTO task_change (task, state, at_ms) SELECT id, 'interrupted', ?1 FROM task WHERE {UNFINISHED}"), params![now])?;
    let n = tx.execute(
        &format!(
            "UPDATE task SET state = 'interrupted', changed_ms = ?1, detail = COALESCE(
               (SELECT CASE what WHEN ?2 THEN ?3 ELSE 'EsyPilot closed during this step, so its result is unknown: ' || what END FROM task_step WHERE task = task.id AND task_step.state = 'acting'),
               'EsyPilot closed before this task ended.') WHERE {UNFINISHED}"
        ),
        params![now, tools::SEND, email::CLOSED],
    )?;
    tx.execute("UPDATE task_step SET state = 'unknown' WHERE state = 'acting'", [])?;
    tx.commit()?;
    prune(db)?;
    Ok(n)
}

/// After `recover` marked something: the newest interrupted task, for the panel to show once.
pub fn show_interrupted(db: &Connection) -> rusqlite::Result<()> {
    let found = db.query_row(
        "SELECT id, request, detail, (SELECT MAX(at_ms) FROM task_change WHERE task = task.id AND state != 'interrupted') FROM task WHERE state = 'interrupted' ORDER BY id DESC LIMIT 1",
        [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i64>>(3)?)),
    ).optional()?;
    let Some((id, request, detail, closed_ms)) = found else { return Ok(()) };
    let steps = db.prepare("SELECT what, state FROM task_step WHERE task = ?1 ORDER BY n")?
        .query_map([id], |r| Ok(Line { what: r.get(0)?, state: r.get(1)?, failed: 0 }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let c = Control::new(&request, false);
    {
        let mut v = c.view.lock().unwrap();
        v.help = (detail == email::CLOSED).then_some(Help::Gmail);
        (v.state, v.note, v.steps, v.closed_ms) = (State::Interrupted, detail, steps, closed_ms);
    }
    *SHOWN.lock().unwrap() = Some(Arc::new(c));
    Ok(())
}

/// Tasks are kept for 30 days (D-049).
fn prune(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let before = now_ms() - 30 * 24 * 3600 * 1000;
    for t in ["task_step", "task_approval", "task_change"] {
        tx.execute(&format!("DELETE FROM {t} WHERE task IN (SELECT id FROM task WHERE changed_ms < ?1 AND NOT {UNFINISHED})"), params![before])?;
    }
    tx.execute(&format!("DELETE FROM task WHERE changed_ms < ?1 AND NOT {UNFINISHED}"), params![before])?;
    tx.commit()
}
