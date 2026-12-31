use super::standin::{lines, reach, Script, EVERY_STATE};
use super::*;
use serde_json::json;
use std::path::PathBuf;

/// One task runs at a time, so these tests take turns.
pub(super) static TURN: Mutex<()> = Mutex::new(());

pub(super) fn db() -> Arc<Mutex<Connection>> {
    crate::logs::init(std::env::temp_dir().join("esypilot-test-logs"));
    let c = Connection::open_in_memory().unwrap();
    crate::storage::migrate(&c).unwrap();
    Arc::new(Mutex::new(c))
}

fn file(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("esypilot-task-{}-{name}.txt", std::process::id()));
    let _ = std::fs::remove_file(&f);
    f
}

pub(super) fn text(db: &Mutex<Connection>, sql: &str) -> String {
    let db = db.lock().unwrap();
    let mut s = db.prepare(sql).unwrap();
    let n = s.column_count();
    let rows = s.query_map([], |r| (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i).map(|v| format!("{v:?}"))).collect::<rusqlite::Result<Vec<_>>>().map(|v| v.join(","))).unwrap();
    rows.map(|r| r.unwrap()).collect::<Vec<_>>().join("\n")
}

fn ends(c: &Control) -> State {
    let until = Instant::now() + Duration::from_secs(5);
    while !c.view().state.ended() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    c.view().state
}

/// Hands that do what a test tells them, and note what was done.
struct Told<C, A> {
    check: C,
    act: A,
    did: Arc<Mutex<Vec<String>>>,
}

impl<C: FnMut(&ToolCall) -> Check + Send, A: FnMut(&ToolCall) -> Outcome + Send> Hands for Told<C, A> {
    fn check(&mut self, call: &ToolCall) -> Check {
        (self.check)(call)
    }
    fn allow(&mut self, _: &ToolCall, always: bool) {
        self.did.lock().unwrap().push(if always { "always".into() } else { "this task".into() });
    }
    fn act(&mut self, call: &ToolCall, _: Option<&Card>, _: &mut dyn FnMut()) -> Outcome {
        self.did.lock().unwrap().push(call.name.clone());
        (self.act)(call)
    }
}

fn go(call: &ToolCall) -> Check {
    Check::Go(call.name.clone())
}

fn done(_: &ToolCall) -> Outcome {
    Outcome::Done { short: "ok".into(), content: "Secret window text".into(), verified: Some(true) }
}

fn card(shown: &str, permission: bool) -> Card {
    Card { title: shown.into(), kept: "Send".into(), permission, ..Card::default() }
}

fn until(c: &Control, state: State) -> View {
    let end = Instant::now() + Duration::from_secs(5);
    while c.view().state != state && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(c.view().state, state);
    c.view()
}

type Did = Arc<Mutex<Vec<String>>>;

fn begin(db: &Arc<Mutex<Connection>>, script: Script, limits: Limits, check: impl FnMut(&ToolCall) -> Check + Send + 'static, act: impl FnMut(&ToolCall) -> Outcome + Send + 'static) -> (Arc<Control>, Did) {
    let did = Did::default();
    (start(db.clone(), "Request", false, Box::new(script), Box::new(Told { check, act, did: did.clone() }), limits).unwrap(), did)
}

#[test]
fn a_whole_task_is_done_and_saved_without_the_models_words() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (db, f) = (db(), file("whole"));
    let c = standin::start(db.clone(), None, &f).unwrap();
    assert!(standin::start(db.clone(), None, &f).is_none(), "one task at a time");
    assert!(reach(&c, State::Done));
    assert_eq!((c.view().note.as_str(), c.view().plan.len(), lines(&f)), ("Model summary.", 3, 3));
    assert_eq!(text(&db, "SELECT n, what, state FROM task_step"), "Integer(1),Text(\"write line\"),Text(\"done\")\nInteger(2),Text(\"send line\"),Text(\"done\")\nInteger(3),Text(\"write line\"),Text(\"done\")");
    assert_eq!(text(&db, "SELECT what, yes FROM task_approval"), "Text(\"send line\"),Integer(1)");
    assert_eq!(text(&db, "SELECT state, sent, received, steps FROM task"), "Text(\"done\"),Integer(5000),Integer(500),Integer(3)");
    let all = ["task", "task_step", "task_approval", "task_change"].map(|t| text(&db, &format!("SELECT * FROM {t}"))).join("\n");
    assert!(all.contains("The person's request") && !all.contains("Model") && !all.contains("Person's answer"), "{all}");
}

#[test]
fn stop_works_in_every_state() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    for state in EVERY_STATE {
        let (db, f) = (db(), file(state.name()));
        let c = standin::start(db.clone(), Some(state), &f).unwrap();
        if state == State::Paused {
            c.pause();
        }
        assert!(reach(&c, state), "{state:?} reached");
        if matches!(state, State::Acting | State::Checking) {
            while lines(&f) == 0 {
                std::thread::sleep(Duration::from_millis(1)); // the action itself is under way, which Stop lets finish
            }
        }
        let before = lines(&f);
        assert!(stop_current());
        assert_eq!(ends(&c), State::Cancelled, "{state:?}");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(lines(&f), before, "{state:?}: no further step");
        assert_eq!(text(&db, "SELECT state FROM task"), "Text(\"cancelled\")");
        assert_eq!(text(&db, "SELECT COUNT(*) FROM task_step WHERE state = 'acting'"), "Integer(0)");
        assert!(!stop_current(), "nothing left to stop");
    }
}

#[test]
fn pause_holds_the_next_step_until_continue() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    for state in [State::Question, State::Acting, State::Approval, State::Checking] {
        let f = file(&format!("pause-{}", state.name()));
        let c = standin::start(db(), Some(state), &f).unwrap();
        assert!(reach(&c, state));
        c.pause();
        let v = c.view();
        c.answer(v.card, if state == State::Question { Said::Words("x".into()) } else { Said::Yes });
        let until = Instant::now() + Duration::from_secs(5);
        while c.view().state != State::Paused && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        let before = lines(&f);
        c.pause(); // a second press changes nothing
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!((c.view().state, lines(&f)), (State::Paused, before), "{state:?}");
        let card = c.view().card;
        assert!(c.answer(card, Said::Yes));
        assert!(reach(&c, State::Done), "{state:?}");
        assert_eq!(lines(&f), 3);
        assert!(!c.answer(card, Said::Yes), "too late");
    }
}

#[test]
fn a_limit_pauses_and_continue_gives_one_more_allowance() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    // Steps done at the first and second pause. The second request reaches the token limit, so its step is not done yet.
    let small = [
        ("steps", Limits { steps: 2, ..LIMITS }, [2, 4]),
        ("tokens", Limits { sent: 2000, ..LIMITS }, [1, 3]),
        ("tokens", Limits { received: 200, ..LIMITS }, [1, 3]),
        ("working time", Limits { work: Duration::from_millis(100), ..LIMITS }, [2, 4]),
    ];
    for (which, limits, steps) in small {
        let db = db();
        let script = Script::new((0..4).map(|_| vec![("write", json!({}))]).collect());
        let (c, did) = begin(&db, script, limits, go, |x| {
            std::thread::sleep(Duration::from_millis(60));
            done(x)
        });
        let paused = || {
            let until = Instant::now() + Duration::from_secs(5);
            while !matches!(c.view().state, State::Paused) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(c.view().note.contains(which), "{which}: {:?}", c.view());
            std::thread::sleep(Duration::from_millis(150)); // waiting is not work
            did.lock().unwrap().len()
        };
        assert_eq!(paused(), steps[0], "{which}");
        assert!(c.answer(c.view().card, Said::Yes));
        assert_eq!(paused(), steps[1], "{which}");
        c.stop();
        assert_eq!(ends(&c), State::Cancelled);
        assert_eq!(text(&db, "SELECT allowances FROM task"), "Integer(2)");
    }
}

#[test]
fn a_yes_covers_only_what_the_card_said() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let shows = Arc::new(Mutex::new("Send to A"));
    let s = shows.clone();
    let script = Script::new(vec![vec![("send", json!({}))]]);
    let (c, did) = begin(&db(), script, LIMITS, move |_| Check::Ask(card(*s.lock().unwrap(), false)), done);
    assert!(reach(&c, State::Approval));
    let first = c.view();
    assert_eq!(first.note, "Send to A");
    assert!(!c.answer(first.card, Said::Words("yes".into())), "words do not approve");
    assert!(!c.answer(first.card, Said::Always), "only a permission is ever given for good");
    *shows.lock().unwrap() = "Send to B";
    assert!(c.answer(first.card, Said::Yes));
    while c.view().card == first.card {
        std::thread::sleep(Duration::from_millis(1));
    }
    let second = c.view();
    assert_eq!((second.state, second.note.as_str()), (State::Approval, "Send to B"));
    assert!(!c.answer(first.card, Said::Yes), "a late click on the first card");
    std::thread::sleep(Duration::from_millis(50));
    assert!(did.lock().unwrap().is_empty());
    assert!(c.answer(second.card, Said::No));
    assert_eq!(ends(&c), State::Failed, "a task is not done when its step was refused");
    assert!(c.view().note.ends_with("Not done, because you said no: Send"), "{}", c.view().note);
    assert!(did.lock().unwrap().is_empty(), "no means no");
}

#[test]
fn a_step_that_cannot_be_saved_is_not_done() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let db = db();
    db.lock().unwrap().execute("DROP TABLE task_step", []).unwrap();
    let (c, did) = begin(&db, Script::new(vec![vec![("write", json!({}))]]), LIMITS, go, done);
    assert_eq!(ends(&c), State::Failed);
    assert!(c.view().note.contains("could not save") && did.lock().unwrap().is_empty());
}

#[test]
fn touching_the_keyboard_pauses_the_task() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let db = db();
    let script = Script::new(vec![vec![("type", json!({})), ("write", json!({}))]]);
    let (c, did) = begin(&db, script, LIMITS, go, |_| Outcome::Touched { short: "You pressed a key.".into() });
    let until = Instant::now() + Duration::from_secs(5);
    while c.view().state != State::Paused && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(c.view().note.starts_with("You pressed a key.\n") && c.view().steps[0].state == "stopped");
    assert!(c.answer(c.view().card, Said::Yes));
    assert_eq!(ends(&c), State::Failed, "the last step was not confirmed");
    assert_eq!(*did.lock().unwrap(), ["type"], "what was planned after it is not done");
    assert_eq!(text(&db, "SELECT state, result FROM task_step"), "Text(\"stopped\"),Text(\"You pressed a key.\")");
}

#[test]
fn a_text_named_afterwards_confirms_only_if_the_app_showed_it() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    for (seen, end) in [("Pressed Send", State::Done), ("Pressed", State::Failed), ("Sent to Dana", State::Failed)] {
        let calls = Script::new(vec![vec![("write", json!({}))], vec![("finish", json!({"summary": "Sent.", "seen": seen}))]]);
        let (c, _) = begin(&db(), calls, LIMITS, go, |_| Outcome::Unclear { content: String::new(), news: vec!["Pressed Send".into()] });
        assert_eq!(ends(&c), end, "{seen}");
        assert_eq!(c.view().note.contains("The app then showed: Pressed Send"), end == State::Done);
    }
}

#[test]
fn done_needs_a_confirmed_last_step() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let one = || Script::new(vec![vec![("write", json!({}))]]);
    let (c, _) = begin(&db(), one(), LIMITS, go, |_| Outcome::Done { short: String::new(), content: String::new(), verified: Some(false) });
    assert_eq!(ends(&c), State::Failed);
    assert!(c.view().note.ends_with("Not confirmed: write"));
    let (c, _) = begin(&db(), one(), LIMITS, go, |_| Outcome::Failed { short: "Greyed out".into(), content: String::new() });
    assert_eq!(ends(&c), State::Failed);
    let (c, _) = begin(&db(), one(), LIMITS, go, |_| panic!("a bug in a tool"));
    assert_eq!(ends(&c), State::Failed);
    let (c, did) = begin(&db(), one(), LIMITS, |_| Check::Refuse("Never".into()), done);
    assert_eq!(ends(&c), State::Done, "nothing was done, so nothing is unconfirmed");
    assert!(did.lock().unwrap().is_empty());
}

#[test]
fn reading_does_not_count_as_confirmation() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let script = || Script::new(vec![vec![("write", json!({})), ("read", json!({}))]]);
    for (written, end) in [(false, State::Failed), (true, State::Done)] {
        let (c, _) = begin(&db(), script(), LIMITS, go, move |x| Outcome::Done { short: String::new(), content: String::new(), verified: (x.name == "write").then_some(written) });
        assert_eq!(ends(&c), end);
    }
}

#[test]
fn a_permission_is_given_once_and_the_step_is_checked_again() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    for (said, noted) in [(Said::Yes, "this task"), (Said::Always, "always")] {
        let db = db();
        let mut asked = 0;
        let check = move |_: &ToolCall| {
            asked += 1;
            match asked {
                // A yes to the app is no yes to the button.
                1 => Check::Ask(card("Let EsyPilot use Excel?", true)),
                _ => Check::Ask(card("Send to Dana", false)),
            }
        };
        let (c, did) = begin(&db, Script::new(vec![vec![("send", json!({}))]]), LIMITS, check, done);
        let v = until(&c, State::Approval);
        assert!(v.permission && c.answer(v.card, said));
        while c.view().card == v.card {
            std::thread::sleep(Duration::from_millis(1));
        }
        let v = until(&c, State::Approval);
        assert!(!v.permission && v.note == "Send to Dana" && did.lock().unwrap().len() == 1);
        assert!(!c.answer(v.card, Said::Always));
        assert!(c.answer(v.card, Said::Yes));
        assert_eq!(ends(&c), State::Done);
        assert_eq!(*did.lock().unwrap(), [noted, "send"]);
        assert_eq!(text(&db, "SELECT what, yes FROM task_approval"), "Text(\"Send\"),Integer(1)\nText(\"Send\"),Integer(1)", "saved without what the card showed");
    }
}

#[test]
fn the_same_step_failing_twice_asks_the_person() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let script = || Script::new((0..4).map(|_| vec![("press", json!({}))]).collect());
    for refuse in [false, true] {
        let check = move |x: &ToolCall| if refuse { Check::Refuse("Never".into()) } else { go(x) };
        let (c, _) = begin(&db(), script(), LIMITS, check, |_| Outcome::Failed { short: "Greyed out".into(), content: String::new() });
        for _ in 0..2 {
            let v = until(&c, State::Paused);
            assert!(v.note.contains("did not work twice"));
            assert!(c.answer(v.card, Said::Yes));
            while c.view().card == v.card && !c.view().state.ended() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        ends(&c);
    }
}

#[test]
fn a_window_windows_keeps_back_pauses_and_then_the_step_is_done() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let db = db();
    let mut tries = 0;
    let (c, did) = begin(&db, Script::new(vec![vec![("type", json!({}))]]), LIMITS, go, move |x| {
        tries += 1;
        if tries == 1 { Outcome::Behind { app: "Excel".into() } } else { done(x) }
    });
    let v = until(&c, State::Paused);
    assert!(v.note.contains("Excel is behind another window") && v.ask.is_some_and(|a| a.needs_you && a.yes == "Bring Excel forward" && a.no.is_empty()));
    assert!(c.answer(v.card, Said::Yes));
    assert_eq!(ends(&c), State::Done);
    assert_eq!(*did.lock().unwrap(), ["type", "type"]);
    assert_eq!(text(&db, "SELECT state FROM task_step"), "Text(\"not started\")\nText(\"done\")");
}

#[test]
fn unfinished_tasks_become_interrupted_and_old_ones_go() {
    let db = db();
    let c = db.lock().unwrap();
    for (id, state, days) in [(1, "acting", 0), (2, "approval", 0), (3, "done", 0), (4, "done", 31), (5, "question", 31)] {
        let at = now_ms() - days * 24 * 3600 * 1000;
        c.execute("INSERT INTO task (id, request, state, started_ms, changed_ms) VALUES (?1, 'r', ?2, ?3, ?3)", params![id, state, at]).unwrap();
        c.execute("INSERT INTO task_step VALUES (?1, 1, 'Press Apply', ?2, '', ?3, NULL)", params![id, if state == "acting" { state } else { "done" }, at]).unwrap();
    }
    assert_eq!(recover(&c).unwrap(), 3);
    assert_eq!(recover(&c).unwrap(), 0);
    drop(c);
    let all = text(&db, "SELECT id, state, detail FROM task ORDER BY id");
    let rows: Vec<&str> = all.lines().collect();
    assert_eq!(rows.len(), 4, "the 31-day-old finished task is gone: {all}");
    assert!(rows[0].contains("interrupted") && rows[0].contains("its result is unknown: Press Apply"));
    assert!(rows[1].contains("interrupted") && rows[1].contains("before this task ended"));
    assert!(rows[2].contains("done"));
    assert_eq!(text(&db, "SELECT task, state FROM task_step WHERE state != 'done'"), "Integer(1),Text(\"unknown\")");
    assert_eq!(text(&db, "SELECT COUNT(*) FROM task_step"), "Integer(4)");
}
