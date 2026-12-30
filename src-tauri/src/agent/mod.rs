//! The task engine (Milestone 4 plan, section 5): one task at a time, from the request to its end. It asks a `Brain`
//! what to do, lets `Hands` do it, saves every change of state before the next action, keeps the limits (D-043), and
//! obeys Stop, Pause and the person's answers. It knows neither the provider (`mind`) nor the automation (`tools`).
//! Until step 7 only test modes start a task (D-030).
mod live;
mod mind;
mod rules;
pub mod standin;
mod tools;
pub mod trial;
pub use live::{behind as behind_test, run as tools_test};
#[cfg(test)]
mod tests;

use crate::gateway::{self, ToolCall, ToolResult, Usage};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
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
}

impl State {
    /// As saved. `interrupted` is only ever written by `recover`.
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
        }
    }

    pub fn ended(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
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

/// What the person is asked before a step. A yes covers exactly this card.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// What the person reads, with what the app shows now. Never saved.
    pub shown: String,
    /// The same in short, for the 30 days: no window text (D-049).
    pub kept: String,
    /// A permission: yes counts for this task, and "always" is offered.
    pub permission: bool,
    /// Stands for everything filled in, ticked and selected in the window, also what `shown` has no room for.
    pub stamp: u64,
}

/// What `Hands` makes of a call before anything is done. `Go` holds the step in short, which is saved.
pub enum Check {
    Go(String),
    Ask(Card),
    Refuse(String),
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
}

/// The last step that shows whether the task was done.
struct Last {
    /// What the person is told if it stays open.
    open: String,
    done: bool,
    news: Vec<String>,
}

impl Last {
    fn not(open: String) -> Self {
        Last { open, done: false, news: vec![] }
    }
}

pub trait Hands: Send {
    fn check(&mut self, call: &ToolCall) -> Check;
    /// The person gave the permission `check` asked for, for this task or always.
    fn allow(&mut self, call: &ToolCall, always: bool);
    /// Does one action; `yes` is the card the person approved for it. Calls `checking` once the action is handed over and
    /// only the reading back is left.
    fn act(&mut self, call: &ToolCall, yes: Option<&Card>, checking: &mut dyn FnMut()) -> Outcome;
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
}

/// What the person can be shown. It lives in memory only; `note` can hold the model's words.
#[derive(Clone, Debug)]
pub struct View {
    pub state: State,
    pub note: String,
    pub plan: Vec<String>,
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
    fn new() -> Self {
        Control {
            view: Mutex::new(View { state: State::Understanding, note: String::new(), plan: Vec::new(), card: 0, permission: false }),
            signals: Mutex::default(),
            changed: Condvar::new(),
            stop: watch::channel(false).0,
        }
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    /// No further step starts, and the request to the provider is dropped. An action already handed over finishes.
    pub fn stop(&self) {
        self.signals.lock().unwrap().stop = true;
        self.stop.send_replace(true);
        self.changed.notify_all();
    }

    /// Stops before the next step.
    pub fn pause(&self) {
        self.signals.lock().unwrap().pause = true;
    }

    /// Answers a question (words), a card (yes or no) or a pause (yes: continue). False if that card is no longer the one
    /// on screen or the answer does not fit it, so a late click never approves something else.
    pub fn answer(&self, card: u64, said: Said) -> bool {
        let v = self.view.lock().unwrap();
        let fits = matches!((v.state, &said), (State::Question, Said::Words(_)) | (State::Approval, Said::Yes | Said::No) | (State::Paused, Said::Yes))
            || (v.permission && matches!((v.state, &said), (State::Approval, Said::Always)));
        if !fits || v.card != card {
            return false;
        }
        self.signals.lock().unwrap().said = Some((card, said));
        self.changed.notify_all();
        true
    }

    fn stopped(&self) -> bool {
        self.signals.lock().unwrap().stop
    }
}

static CURRENT: Mutex<Option<Arc<Control>>> = Mutex::new(None);

/// Stops the running task. False if there is none.
pub fn stop_current() -> bool {
    CURRENT.lock().unwrap().as_ref().map(|c| c.stop()).is_some()
}

/// Starts a task on its own thread. None if one is running, or if it could not be saved: a task that is not saved is not
/// started.
pub fn start(db: Arc<Mutex<Connection>>, request: &str, mut brain: Box<dyn Brain>, mut hands: Box<dyn Hands>, limits: Limits) -> Option<Arc<Control>> {
    let mut current = CURRENT.lock().unwrap();
    if current.is_some() {
        return None;
    }
    let id = {
        let db = db.lock().unwrap();
        prune(&db).unwrap_or_else(|e| warn!("old tasks could not be deleted: {e}"));
        create(&db, request).map_err(|e| warn!("the task could not be saved, so it was not started: {e}")).ok()?
    };
    let c = Arc::new(Control::new());
    *current = Some(c.clone());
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
        if t.to(end.state, &end.shown, &end.kept).is_err() {
            t.show(State::Failed, "EsyPilot could not save the task, so it stopped.");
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
}

impl End {
    fn failed(why: &str) -> Self {
        End { state: State::Failed, shown: why.into(), kept: why.into() }
    }

    fn stopped() -> Self {
        End { state: State::Cancelled, shown: "Stopped.".into(), kept: String::new() }
    }
}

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
        self.to(state, "", "")?;
        let (answer, u) = brain.next(results, self.c.stop.subscribe());
        self.used.input += u.input;
        self.used.output += u.output;
        self.used.cache_read += u.cache_read;
        self.used.cache_write += u.cache_write;
        if self.c.stopped() {
            return Err(End::stopped());
        }
        let answer = answer.map_err(|e| End::failed(&e.to_string()))?;
        if answer.calls.is_empty() {
            return Err(self.finish(answer.text, None));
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
                    Ok("The person sees the new plan.".into())
                }
                None => Err("\"steps\" must be a list of texts.".into()),
            },
            "ask_person" => match words("question") {
                Some(q) => match self.wait(State::Question, &q, "")? {
                    Said::Words(w) => Ok(w),
                    _ => Err("The person did not answer.".into()), // `Control::answer` lets only words through
                },
                None => Err("\"question\" is missing.".into()),
            },
            "finish" => return Err(self.finish(words("summary").unwrap_or_default(), words("seen"))),
            _ => return self.step(hands, call),
        })
    }

    fn step(&mut self, hands: &mut dyn Hands, call: &ToolCall) -> Result<Result<String, String>, End> {
        // A yes covers exactly what the card said: if the check now says something else, EsyPilot asks again.
        let mut approved: Option<Card> = None;
        loop {
            self.gate()?;
            let (what, yes) = match hands.check(call) {
                Check::Go(what) => (what, None),
                Check::Ask(card) if approved.as_ref() == Some(&card) => (card.kept.clone(), Some(card)),
                Check::Ask(card) => {
                    self.c.view.lock().unwrap().permission = card.permission;
                    let said = self.wait(State::Approval, &card.shown, "")?;
                    let yes = !matches!(said, Said::No);
                    self.save(|db, id, now| db.execute("INSERT INTO task_approval (task, what, yes, at_ms) VALUES (?1, ?2, ?3, ?4)", params![id, card.kept, yes, now]))?;
                    if !yes {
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
                Check::Refuse(why) => return self.failed(format!("{} {}", call.name, call.args.as_ref().map(|a| a.to_string()).unwrap_or_default()), why),
            };
            self.steps += 1;
            let n = self.steps;
            self.save(|db, id, now| db.execute("INSERT INTO task_step (task, n, what, state, result, started_ms) VALUES (?1, ?2, ?3, 'acting', '', ?4)", params![id, n, what, now]))?;
            self.to(State::Acting, &what, "")?;
            if self.c.stopped() {
                // Stopped while the step was being saved: it is not started.
                self.step_ended(n, "not started", "")?;
                return Err(End::stopped());
            }
            let mut saved = Ok(());
            let outcome = hands.act(call, yes.as_ref(), &mut || saved = self.to(State::Checking, &what, ""));
            let (state, short) = match &outcome {
                Outcome::Done { short, verified: Some(false), .. } => ("not confirmed", short.clone()),
                Outcome::Done { short, .. } => ("done", short.clone()),
                Outcome::Unclear { .. } => ("not confirmed", "Done, but not confirmed.".into()),
                Outcome::Failed { short, .. } => ("failed", short.clone()),
                Outcome::Touched { short } => ("stopped", short.clone()),
                Outcome::Behind { app } => ("not started", format!("Windows keeps {app} behind another window. Click it, then Continue.")),
            };
            self.step_ended(n, state, &short)?;
            saved?;
            match outcome {
                Outcome::Done { content, verified, .. } => {
                    if let Some(v) = verified {
                        self.last = Some(Last { done: v, ..Last::not(format!("Not confirmed: {what}")) });
                    }
                    self.failures.remove(&what);
                    return Ok(Ok(if verified == Some(false) { format!("{content}\nEsyPilot could not confirm in the app that this worked.") } else { content }));
                }
                Outcome::Unclear { content, news } => {
                    self.last = Some(Last { news, ..Last::not(format!("Not confirmed: {what}")) });
                    self.failures.remove(&what);
                    return Ok(Ok(format!("{content}\nEsyPilot could not confirm in the app that this worked. If one of these new texts shows that it did, give that text to finish as \"seen\".")));
                }
                Outcome::Failed { content, .. } => {
                    self.last = Some(Last::not(format!("Not confirmed: {what}")));
                    return self.failed(what, content);
                }
                Outcome::Touched { .. } => {
                    self.last = Some(Last::not(format!("Not confirmed: {what}")));
                    self.wait(State::Paused, &short, &short)?;
                    return Ok(Err("The person used the keyboard or mouse, or another window came forward, so this step stopped part-way. Look at the window again before going on.".into()));
                }
                // The click on Continue gives EsyPilot the right to bring the window forward. Then the same step again,
                // checked again; nothing had been done.
                Outcome::Behind { .. } => {
                    self.wait(State::Paused, &short, &short)?;
                }
            }
        }
    }

    /// A step that did not work, for the model to react to. The second time in a row the person decides whether to go on.
    fn failed(&mut self, what: String, why: String) -> Result<Result<String, String>, End> {
        let n = self.failures.entry(what).or_insert(0);
        *n += 1;
        if *n >= 2 {
            *n = 0;
            self.wait(State::Paused, "The same step did not work twice.", "The same step did not work twice.")?;
        }
        Ok(Err(why))
    }

    /// "Done" only if the last step was confirmed in the app, or if nothing had to be done. A text the model names now
    /// confirms it only if it really was new after that step, and the person is shown which text it was (D-056).
    fn finish(&self, text: String, seen: Option<String>) -> End {
        match &self.last {
            Some(l) if !l.done => {
                if let Some(s) = seen.and_then(|s| l.news.iter().find(|n| n.trim() == s)) {
                    let shown = format!("{text}\nThe app then showed: {s}");
                    return End { state: State::Done, shown: shown.trim().into(), kept: String::new() };
                }
                let kept = l.open.clone();
                End { state: State::Failed, shown: if text.is_empty() { kept.clone() } else { format!("{text}\n{kept}") }, kept }
            }
            None if text.trim().is_empty() => End::failed("The model gave no answer."),
            _ => End { state: State::Done, shown: text, kept: String::new() },
        }
    }

    /// Before every request and every step: Stop, then Pause, then the limits.
    fn gate(&mut self) -> Result<(), End> {
        loop {
            if self.c.stopped() {
                return Err(End::stopped());
            }
            if std::mem::take(&mut self.c.signals.lock().unwrap().pause) {
                self.wait(State::Paused, "Paused.", "Paused.")?;
            } else if let Some(which) = self.over() {
                let why = format!("This task has reached its limit of {which}.");
                self.wait(State::Paused, &why, &why)?;
                self.allowances += 1;
            } else {
                return Ok(());
            }
        }
    }

    fn over(&self) -> Option<&'static str> {
        let (l, n) = (&self.limits, self.allowances);
        let work = self.work + self.working();
        if self.steps >= l.steps * n {
            Some("steps")
        } else if work >= l.work * n {
            Some("working time")
        } else if self.used.input >= l.sent * n as u64 || self.used.output >= l.received * n as u64 {
            Some("tokens")
        } else {
            None
        }
    }

    /// Work done in the present state so far.
    fn working(&self) -> Duration {
        if self.c.view.lock().unwrap().state.waits() { Duration::ZERO } else { self.since.elapsed() }
    }

    /// Shows a question, a card or a pause and waits for its answer. Stop ends the task from here too. It never answers
    /// itself by waiting.
    fn wait(&mut self, state: State, shown: &str, kept: &str) -> Result<Said, End> {
        self.to(state, shown, kept)?;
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
    fn to(&mut self, state: State, shown: &str, kept: &str) -> Result<(), End> {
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
        self.show(state, shown);
        Ok(())
    }

    fn show(&self, state: State, note: &str) {
        let mut v = self.c.view.lock().unwrap();
        v.card += state.waits() as u64;
        v.state = state;
        v.note = note.into();
    }

    fn step_ended(&self, n: u32, state: &str, result: &str) -> Result<(), End> {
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
               (SELECT 'EsyPilot closed during this step, so its result is unknown: ' || what FROM task_step WHERE task = task.id AND task_step.state = 'acting'),
               'EsyPilot closed before this task ended.') WHERE {UNFINISHED}"
        ),
        params![now],
    )?;
    tx.execute("UPDATE task_step SET state = 'unknown' WHERE state = 'acting'", [])?;
    tx.commit()?;
    prune(db)?;
    Ok(n)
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
