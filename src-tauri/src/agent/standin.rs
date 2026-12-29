//! A scripted stand-in for the model and the tools (Milestone 4 plan, step 2), for the tests only. It presses nothing:
//! its actions write a line to a file. It shows that the engine keeps its rules and says nothing about Gemini.
use super::*;
use crate::gateway::{Error, Kind};
use crate::storage;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const EVERY_STATE: [State; 7] = [State::Understanding, State::Planning, State::Question, State::Acting, State::Approval, State::Checking, State::Paused];

/// Answers in order; then it says it is finished.
pub struct Script {
    pub answers: VecDeque<Vec<(&'static str, Value)>>,
    /// Understanding or Planning: the first such request gets no reply until it is stopped.
    pub hold: Option<State>,
    pub usage: Usage,
    asked: u32,
}

impl Script {
    pub fn new(answers: Vec<Vec<(&'static str, Value)>>) -> Self {
        Script { answers: answers.into(), hold: None, usage: Usage { input: 1000, output: 100, ..Usage::default() }, asked: 0 }
    }
}

impl Brain for Script {
    fn next(&mut self, _: Vec<ToolResult>, stop: watch::Receiver<bool>) -> (Result<Answer, Error>, Usage) {
        self.asked += 1;
        if self.hold == Some(if self.asked == 1 { State::Understanding } else { State::Planning }) {
            while !*stop.borrow() {
                std::thread::sleep(Duration::from_millis(2));
            }
            return (Err(Error::new(Kind::Stopped, "stopped")), Usage::default());
        }
        let calls = self.answers.pop_front().unwrap_or_default().into_iter().enumerate();
        let calls = calls.map(|(i, (name, args))| ToolCall { id: format!("{}-{i}", self.asked), name: name.into(), args: Ok(args) }).collect();
        (Ok(Answer { text: "The stand-in is finished.".into(), calls }), self.usage)
    }
}

/// "write" is done at once, "send" asks first. Each action adds a line to `file` before anything else happens.
struct Writer {
    file: PathBuf,
    /// Acting or Checking: every action stays there for `busy`.
    hold: Option<State>,
    busy: Duration,
}

impl Hands for Writer {
    fn check(&mut self, call: &ToolCall) -> Check {
        let what = format!("{} line", call.name);
        if call.name == "send" { Check::Ask(Card { shown: what.clone(), kept: what, permission: false, stamp: 0 }) } else { Check::Go(what) }
    }

    fn allow(&mut self, _: &ToolCall, _: bool) {}

    fn act(&mut self, call: &ToolCall, _: Option<&Card>, checking: &mut dyn FnMut()) -> Outcome {
        let wrote = std::fs::OpenOptions::new().create(true).append(true).open(&self.file).and_then(|mut f| writeln!(f, "{}", call.name));
        if self.hold == Some(State::Acting) {
            std::thread::sleep(self.busy);
        }
        checking();
        if self.hold == Some(State::Checking) {
            std::thread::sleep(self.busy);
        }
        Outcome::Done { short: "line written".into(), content: "written".into(), verified: Some(wrote.is_ok()) }
    }
}

/// The scripted task: a plan, a step, a step that needs approval, a question, a last step. It passes through every state
/// but Paused.
pub fn start_with(db: Arc<Mutex<Connection>>, hold: Option<State>, busy: Duration, file: &Path) -> Option<Arc<Control>> {
    let mut script = Script::new(vec![
        vec![("update_plan", json!({"steps": ["Write", "Send", "Write again"]})), ("write", json!({}))],
        vec![("send", json!({}))],
        vec![("ask_person", json!({"question": "Model question?"}))],
        vec![("write", json!({}))],
        vec![("finish", json!({"summary": "Model summary."}))],
    ]);
    script.hold = hold;
    super::start(db, "The person's request", Box::new(script), Box::new(Writer { file: file.into(), hold, busy }), LIMITS)
}

pub fn start(db: Arc<Mutex<Connection>>, hold: Option<State>, file: &Path) -> Option<Arc<Control>> {
    start_with(db, hold, Duration::from_millis(300), file)
}

/// Answers whatever comes up until the task is in `target`. False if it ended first or 20 s passed.
pub fn reach(c: &Control, target: State) -> bool {
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        let v = c.view();
        if v.state == target {
            return true;
        }
        match v.state {
            State::Question => c.answer(v.card, Said::Words("Person's answer".into())),
            State::Approval | State::Paused => c.answer(v.card, Said::Yes),
            s if s.ended() => return false,
            _ => true,
        };
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

pub fn lines(file: &Path) -> usize {
    std::fs::read_to_string(file).map_or(0, |t| t.lines().count())
}

fn state_named(name: &str) -> Option<State> {
    EVERY_STATE.into_iter().find(|s| s.name() == name)
}

/// `esypilot.exe --task-hold <state>`: brings the scripted task into that state, writes the file `ready` and stays there
/// until it is killed. `any` runs one task after another instead.
pub fn hold(args: &[String]) -> i32 {
    let dir = crate::data_dir();
    crate::logs::init(dir.join("logs"));
    let (db, _) = storage::open(&dir.join("esypilot.db"));
    let (db, acts) = (Arc::new(Mutex::new(db)), dir.join("acts.txt"));
    let state = args.first().and_then(|a| state_named(a));
    while state.is_none() {
        let Some(c) = start_with(db.clone(), Some(State::Acting), Duration::from_millis(5), &acts) else { return 1 };
        let _ = std::fs::write(dir.join("ready"), "");
        reach(&c, State::Done);
    }
    let Some((c, state)) = start_with(db, state, Duration::from_secs(600), &acts).zip(state) else { return 1 };
    if state == State::Paused {
        c.pause();
    }
    if !reach(&c, state) || std::fs::write(dir.join("ready"), "").is_err() {
        return 1;
    }
    std::thread::sleep(Duration::from_secs(600));
    1
}

/// `esypilot.exe --task-test <out.json>`: EsyPilot is killed in every state, then really started again. The task must be
/// marked interrupted, say which step was under way, and nothing may be done again. Then killed 20 times at odd moments.
pub fn kill_test(args: &[String]) -> i32 {
    use crate::selftest::Check;
    let Some(out) = args.first().map(PathBuf::from) else { return 1 };
    let root = out.with_file_name("kills");
    let run = |dir: &Path, args: &[&str]| {
        std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(args).env("ESYPILOT_DATA_DIR", dir).spawn()
    };
    let within = |secs: u64, mut done: Box<dyn FnMut() -> bool + '_>| {
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    };
    // The newest task as saved: state, detail, and how many of its steps are unknown.
    let saved = |dir: &Path| -> Option<(String, String, u32)> {
        let db = Connection::open(dir.join("esypilot.db")).ok()?;
        let _ = db.busy_timeout(Duration::from_secs(2));
        db.query_row("SELECT state, detail, (SELECT COUNT(*) FROM task_step WHERE task = task.id AND state = 'unknown') FROM task ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().ok()?
    };
    let mut checks = Vec::new();
    for state in EVERY_STATE {
        let dir = root.join(state.name());
        let _ = std::fs::create_dir_all(&dir);
        let mut child = match run(&dir, &["--task-hold", state.name()]) {
            Ok(c) => c,
            Err(e) => {
                checks.push(Check { name: "task_killed_then_restarted", pass: Some(false), detail: format!("{}: {e}", state.name()) });
                continue;
            }
        };
        let ready = within(30, Box::new(|| dir.join("ready").exists()));
        let _ = child.kill();
        let _ = child.wait();
        let (before, acts) = (saved(&dir), lines(&dir.join("acts.txt")));
        let app = run(&dir, &["--minimized"]);
        let marked = within(40, Box::new(|| saved(&dir).is_some_and(|s| s.0 == "interrupted")));
        std::thread::sleep(Duration::from_secs(2)); // time in which it could wrongly go on
        let (after, again) = (saved(&dir), lines(&dir.join("acts.txt")));
        if let Ok(mut a) = app {
            let _ = a.kill();
            let _ = a.wait();
        }
        let busy = matches!(state, State::Acting | State::Checking);
        let told = after.as_ref().is_some_and(|a| a.1.contains("its result is unknown: write line") == busy && a.2 == busy as u32);
        let ok = ready && before.as_ref().is_some_and(|b| b.0 == state.name()) && marked && told && acts == again;
        checks.push(Check { name: "task_killed_then_restarted", pass: Some(ok), detail: format!("killed while {}: saved as {before:?}; after the restart {after:?}; actions {acts} then {again}", state.name()) });
    }
    let (mut good, mut seen, mut bad) = (0, std::collections::BTreeMap::new(), Vec::new());
    for k in 0..20u64 {
        let dir = root.join(format!("any-{k}"));
        let _ = std::fs::create_dir_all(&dir);
        let Ok(mut child) = run(&dir, &["--task-hold", "any"]) else { continue };
        let ready = within(30, Box::new(|| dir.join("ready").exists()));
        std::thread::sleep(Duration::from_millis(50 + k * 37 % 400));
        let _ = child.kill();
        let _ = child.wait();
        let was = saved(&dir).map(|s| s.0).unwrap_or_default();
        let (db, kept) = storage::open(&dir.join("esypilot.db"));
        let recovered = recover(&db).is_ok();
        let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(-1);
        let open = count(&format!("SELECT COUNT(*) FROM task WHERE {UNFINISHED}"));
        // Every action was saved before it was done; the kill may fall between the two.
        let (steps, acts) = (count("SELECT COUNT(*) FROM task_step"), lines(&dir.join("acts.txt")) as i64);
        let ok = ready && recovered && kept.is_none() && open == 0 && (steps - acts == 0 || steps - acts == 1);
        good += ok as u32;
        *seen.entry(was.clone()).or_insert(0) += 1;
        if !ok {
            bad.push(format!("kill {k} while {was}: database kept aside {kept:?}, unfinished {open}, steps saved {steps}, actions done {acts}"));
        }
    }
    checks.push(Check { name: "task_killed_at_odd_moments", pass: Some(good == 20), detail: format!("{good} of 20 good; states at the kill {seen:?}; {}", bad.join("; ")) });
    for c in &checks {
        println!("{}  {}: {}", if c.pass == Some(true) { "PASS" } else { "FAIL" }, c.name, c.detail);
    }
    let failed = checks.iter().filter(|c| c.pass != Some(true)).count();
    let _ = std::fs::write(&out, serde_json::to_string_pretty(&json!({ "checks": checks })).unwrap_or_default());
    (failed > 0) as i32
}
