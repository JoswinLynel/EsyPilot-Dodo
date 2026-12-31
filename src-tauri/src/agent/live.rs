//! The 20 tools on real windows (Milestone 4 plan, step 3), part of `--automation-test`: the engine and the real hands
//! with a scripted stand-in for the model, on the tests' own window and folder. No provider is asked anything.
use super::tools::{tools, Desk};
use super::*;
use crate::automation::fixture::Fixture;
use crate::automation::{apps, permits, snapshot, tools as controls, uia, windows as wins};
use crate::selftest::Check as Test;
use serde_json::{json, Value};
use std::path::Path;

/// Calls one tool after another. In the arguments "@button \"Apply\"" stands for the id on the line with that text in
/// what the tools last returned, as a model would read it there; with "#" the first such line.
struct Reader {
    calls: std::vec::IntoIter<(&'static str, Value)>,
    lines: Vec<String>,
    results: Arc<Mutex<Vec<ToolResult>>>,
}

impl Reader {
    fn fill(&self, v: Value) -> Value {
        match v {
            Value::String(s) if s.starts_with(['@', '#']) => {
                let has = |l: &&String| l.contains(&s[1..]);
                let line = if s.starts_with('@') { self.lines.iter().rev().find(has) } else { self.lines.iter().find(has) };
                let line = line.map(|l| l.trim_start_matches("Another window of this app: ").trim_start_matches("Its window is "));
                json!(line.and_then(|l| l.split([' ', '.']).next()).unwrap_or("not found"))
            }
            Value::Object(o) => o.into_iter().map(|(k, v)| (k, self.fill(v))).collect(),
            v => v,
        }
    }
}

impl Brain for Reader {
    fn next(&mut self, results: Vec<ToolResult>, _: watch::Receiver<bool>) -> (Result<Answer, gateway::Error>, Usage) {
        self.lines.extend(results.iter().flat_map(|r| r.content.lines().map(String::from)));
        self.results.lock().unwrap().extend(results);
        let calls = self.calls.next().map(|(name, args)| ToolCall { id: "1".into(), name: name.into(), args: Ok(self.fill(args)) }).into_iter().collect();
        (Ok(Answer { text: "Finished.".into(), calls }), Usage::default())
    }
}

struct Ran {
    end: State,
    results: Vec<ToolResult>,
    /// Every card and pause that came up.
    cards: Vec<View>,
}

impl Ran {
    fn said(&self, i: usize) -> &str {
        self.results.get(i).map_or("", |r| &r.content)
    }
    fn ok(&self, i: usize) -> bool {
        self.results.get(i).is_some_and(|r| !r.is_error)
    }
}

/// Runs the calls as one task. `person` answers each card.
fn task(db: &Arc<Mutex<Connection>>, desk: Desk, calls: Vec<(&'static str, Value)>, mut person: impl FnMut(&View) -> Said) -> Ran {
    let known = tools(false);
    assert!(calls.iter().all(|c| known.iter().any(|t| t.name == c.0)));
    let results = Arc::new(Mutex::new(Vec::new()));
    let brain = Reader { calls: calls.into_iter(), lines: vec![], results: results.clone() };
    let Some(c) = start(db.clone(), "The automation test", false, Box::new(brain), Box::new(desk), LIMITS) else { return Ran { end: State::Failed, results: vec![], cards: vec![] } };
    let mut cards: Vec<View> = Vec::new();
    let until = Instant::now() + Duration::from_secs(180);
    let end = loop {
        let v = c.view();
        if v.state.ended() {
            break v.state;
        }
        if v.state.waits() && cards.last().is_none_or(|l| l.card != v.card) {
            cards.push(v.clone());
            c.answer(v.card, person(&v));
        }
        if Instant::now() > until {
            c.stop();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let results = std::mem::take(&mut *results.lock().unwrap());
    Ran { end, results, cards }
}

/// What a control of the test window holds now, read without the tools under test.
fn holds(fx: &Fixture, id: &'static str) -> String {
    let h = fx.hwnd.0 as isize;
    uia::call(Duration::from_secs(5), move |u| {
        let s = snapshot::take(u, h)?;
        let Some((_, sel)) = s.by_automation_id(id) else { return Ok(String::new()) };
        snapshot::find_again(u, sel).map(|(e, _)| unsafe { controls::text_of(&e) })
    }).unwrap_or_else(|e| format!("{e:?}"))
}

/// Asks a window this test opened to close.
pub fn close(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    let _ = unsafe { PostMessageW(Some(wins::hwnd(hwnd)), WM_CLOSE, Default::default(), Default::default()) };
}

pub fn run(db: &Arc<Mutex<Connection>>, scratch: &Path) -> Vec<Test> {
    let mut checks = Vec::new();
    let mut add = |name: &'static str, pass: Option<bool>, detail: String| checks.push(Test { name, pass, detail });
    let fx = match Fixture::start(scratch) {
        Ok(f) => f,
        Err(e) => {
            add("agent_tools", Some(false), e);
            return checks;
        }
    };
    let title = wins::info(fx.hwnd).title;
    let provider = "tools-test"; // so that nothing the rest of the suite allowed counts here
    let desk = || Desk::new(db.clone(), provider, "Google").for_test_windows(&[fx.pid]);
    let granted = || {
        // The window's own app, as if the person had said yes before.
        let _ = permits::grant_app(&db.lock().unwrap(), "powershell.exe", "", provider);
        desk()
    };
    let yes = |_: &View| Said::Yes;
    let window = || json!({"window": format!("@powershell.exe \"{title}\"")});
    let first = || vec![("list_windows", json!({})), ("inspect_window", window())];

    // Before the yes, no title; one card for the whole task; everything here is done without a further question.
    let blind = task(db, desk(), vec![("list_windows", json!({}))], yes);
    let hidden = !blind.said(0).contains(&title) && blind.said(0).contains("powershell.exe");
    let mut calls = vec![("list_windows", json!({})), ("inspect_window", json!({"window": "@ powershell.exe"}))];
    calls.extend([
        ("set_text", json!({"control": "@edit \"Name\"", "text": "Ada"})),
        ("press_button", json!({"control": "@button \"Apply\"", "expect": "Applied"})),
        ("set_toggle", json!({"control": "@check box \"Remember\"", "on": true})),
        ("select_item", json!({"control": "@radio button \"Large\""})),
        ("select_item", json!({"control": "@list item \"Blue\""})),
        ("expand_collapse", json!({"control": "#tree (not selected, can be opened", "open": true})),
        ("expand_collapse", json!({"control": "#tree (not selected, can be opened", "open": false})),
        ("press_button", json!({"control": "@button \"Open dialog\"", "expect": "window opens"})),
        ("inspect_window", json!({"window": "@ powershell.exe"})),
        ("inspect_window", json!({"window": "@\"Fixture dialog\""})),
        ("press_button", json!({"control": "@button \"OK\"", "expect": "window closes"})),
        ("read_text", json!({"control": "@edit \"Name\""})),
        ("finish", json!({"summary": "All done."})),
    ]);
    let others = wins::list().iter().filter(|w| w.pid != fx.pid && w.image.to_lowercase().ends_with("powershell.exe")).count();
    let r = task(db, desk(), calls, yes);
    let good = (0..14).filter(|i| r.ok(*i)).count();
    let once = r.cards.len() == 1 && r.cards[0].permission && r.cards[0].note.contains("sent to Google");
    let kept = permits::Permits::load(&db.lock().unwrap(), provider).apps.is_empty();
    let real = [holds(&fx, "name"), holds(&fx, "status")];
    add("agent_task_with_one_question", Some(hidden && r.end == State::Done && good == 14 && once && kept && real == ["Ada", "Dialog closed"] && r.said(13).contains("Ada")),
        format!("title hidden before the yes {hidden}; ended {:?}, {good} of 14 calls worked; cards {:?}; not kept for good {kept}; window holds {real:?}; other powershell windows {others}; {:?}", r.end, r.cards.iter().map(|c| &c.note).collect::<Vec<_>>(),
            r.results.iter().filter(|x| x.is_error || x.content.contains("not confirm")).map(|x| (&x.name, &x.content)).collect::<Vec<_>>()));

    let r = task(db, granted(), [first(), vec![("choose_menu", json!({"window": window()["window"], "path": ["File", "Recent", "Report.txt"], "expect": "Opened Report.txt"}))]].concat(), yes);
    add("agent_choose_menu", Some(r.end == State::Done && r.cards.is_empty() && holds(&fx, "status") == "Opened Report.txt"), format!("{:?}: {}", r.end, r.said(2)));

    // Asks every time: no means no, yes means exactly this.
    let send = || [first(), vec![("press_button", json!({"control": "@button \"Send\"", "expect": "Pressed Send"}))]].concat();
    fx.command("status Waiting");
    std::thread::sleep(Duration::from_millis(400));
    let no = task(db, granted(), send(), |_| Said::No);
    let after_no = holds(&fx, "status");
    let ok = task(db, granted(), send(), yes);
    let after_yes = holds(&fx, "status");
    let shown = ok.cards.first().map(|c| c.note.clone()).unwrap_or_default();
    add("agent_asks_before_sending", Some(no.cards.len() == 1 && after_no == "Waiting" && !no.ok(2) && ok.cards.len() == 1 && after_yes == "Pressed Send" && ok.end == State::Done && shown.contains("Name: Ada") && !shown.contains("fixture-secret")),
        format!("after no: {after_no:?}; after yes: {after_yes:?}; the card: {shown:?}"));

    // The content changes while the card is up: the yes counts for nothing and EsyPilot asks again.
    fx.command("status Waiting");
    std::thread::sleep(Duration::from_millis(400));
    let change = |text: &str| {
        let (h, text) = (fx.hwnd.0 as isize, text.to_string());
        let sel = uia::call(Duration::from_secs(5), move |u| snapshot::take(u, h)).ok().and_then(|s| s.by_automation_id("name").map(|(_, x)| x.clone()));
        let p = permits::Permits { apps: vec!["powershell.exe".into()], ..Default::default() };
        sel.is_some_and(|x| controls::act(&p, &x, controls::Action::SetText(text), None).is_ok_and(|d| d.verified))
    };
    let mut n = 0;
    let r = task(db, granted(), send(), |_| {
        n += 1;
        if n > 1 {
            return Said::No;
        }
        change("Mallory");
        Said::Yes
    });
    let status = holds(&fx, "status");
    add("agent_yes_refused_once_the_content_changes", Some(r.cards.len() == 2 && r.cards[1].note.contains("Name: Mallory") && status == "Waiting"),
        format!("{} cards; the second: {:?}; status {status:?}", r.cards.len(), r.cards.get(1).map(|c| &c.note)));
    // The same at the last moment, after the engine's own second look: the action itself compares.
    let mut d = granted();
    let call = |name: &str, args: Value| ToolCall { id: "1".into(), name: name.into(), args: Ok(args) };
    let content = |o: Outcome| match o {
        Outcome::Done { content, .. } | Outcome::Unclear { content, .. } | Outcome::Failed { content, .. } => content,
        Outcome::Touched { short } => short,
        Outcome::Behind { app } => format!("behind: {app}"),
        Outcome::Again { short, .. } | Outcome::Ends { short, .. } => short,
    };
    let find = |text: &str, what: &str| text.lines().find(|l| l.contains(what)).and_then(|l| l.split(' ').next()).unwrap_or("none").to_string();
    let list = content(d.act(&call("list_windows", json!({})), None, &mut || ()));
    let look = content(d.act(&call("inspect_window", json!({"window": find(&list, &title)})), None, &mut || ()));
    let press = call("press_button", json!({"control": find(&look, "button \"Send\""), "expect": "Pressed Send"}));
    let outcome = match d.check(&press) {
        Check::Ask(card) => {
            change("Eve");
            content(d.act(&press, Some(&card), &mut || ()))
        }
        Check::Go(w) | Check::Refuse(w) => format!("did not ask: {w}"),
        Check::Choose(c) => format!("asked who: {}", c.title),
        Check::Ends { told, .. } => format!("ended: {told}"),
    };
    let status = holds(&fx, "status");
    add("agent_yes_refused_at_the_last_moment", Some(outcome.contains("changed after you approved") && status == "Waiting"), format!("{outcome:?}; status {status:?}"));

    // Replacing text asks, what EsyPilot wrote itself does not; passwords never; a yes to nothing is needed for reading.
    let r = task(db, granted(), [first(), vec![
        ("set_text", json!({"control": "@edit \"Name\"", "text": "Grace"})),
        ("set_text", json!({"control": "@edit \"Name\"", "text": "Grace Hopper"})),
        ("set_text", json!({"control": "@edit \"Password\"", "text": "x"})),
        ("read_text", json!({"control": "@edit \"Password\""})),
        ("set_text", json!({"control": "@edit \"Name\"", "text": ""})),
    ]].concat(), yes);
    let leaked = r.results.iter().any(|x| x.content.contains("fixture-secret"));
    add("agent_replacing_asks_and_passwords_never", Some(r.cards.len() == 1 && r.cards[0].note.contains("Eve") && !r.ok(4) && !r.ok(5) && !leaked && r.ok(6) && holds(&fx, "name").is_empty()),
        format!("cards {:?}; password: {:?} and {:?}; password in any result {leaked}", r.cards.iter().map(|c| &c.note).collect::<Vec<_>>(), r.said(4), r.said(5)));

    // Keyboard and pointer, on the window in front.
    let r = task(db, granted(), [first(), vec![
        ("bring_forward", window()),
        ("type_text", json!({"control": "@edit \"Name\"", "text": "Zoë 🙂"})),
        ("press_keys", json!({"control": "@edit \"Name\"", "keys": "Home"})),
        ("press_keys", json!({"control": "@edit \"Name\"", "keys": "Delete", "expect": "oë 🙂"})),
        ("press_keys", json!({"control": "@edit \"Name\"", "keys": "Win+R"})),
        ("click_at", json!({"control": "@button \"Apply\"", "expect": "Applied"})),
    ]].concat(), yes);
    let name = holds(&fx, "name");
    let asked: Vec<&str> = r.cards.iter().map(|c| c.note.lines().next().unwrap_or("")).collect();
    add("agent_keys_and_pointer", Some(asked.len() == 2 && asked[0].contains("Delete") && asked[1].contains("use your mouse") && (2..6).all(|i| r.ok(i)) && !r.ok(6) && r.ok(7) && r.end == State::Done && name == "oë 🙂"),
        format!("asked {asked:?}; field {name:?}; {:?}", r.results.iter().skip(2).map(|x| (&x.name, &x.content)).collect::<Vec<_>>()));

    let r = task(db, granted(), [first(), (0..2).map(|_| ("press_button", json!({"control": "@button \"Unavailable\"", "expect": "x"}))).collect()].concat(), yes);
    add("agent_same_step_failing_twice_pauses", Some(r.cards.len() == 1 && r.cards[0].state == State::Paused), format!("{:?}; {}", r.cards.iter().map(|c| (c.state, &c.note)).collect::<Vec<_>>(), r.said(2)));

    // The exception above is for the test's own windows only: without it the same window is never used, even if allowed.
    let never = task(db, Desk::new(db.clone(), provider, "Google"), vec![("list_windows", json!({})), ("find_apps", json!({"name": "powershell"})), ("find_apps", json!({"name": "command prompt"}))], yes);
    let mut d = granted();
    let list = content(d.act(&call("list_windows", json!({})), None, &mut || ()));
    let inspect = call("inspect_window", json!({"window": find(&list, &title)}));
    let with = matches!(d.check(&inspect), Check::Go(_));
    let direct = match d.for_test_windows(&[]).check(&inspect) {
        Check::Refuse(why) if with => Some(why),
        _ => None,
    };
    add("agent_never_uses_script_windows", Some(!never.said(0).contains("powershell") && !never.said(1).lines().any(|l| l.starts_with('a')) && !never.said(2).lines().any(|l| l.starts_with('a')) && direct.is_some()),
        format!("windows listed without it: {}; searching for it: {:?}; asked for directly: {direct:?}", !never.said(0).contains("powershell"), never.said(1)));

    // Files: the folder asks once, the newest first; a script is not opened, an unknown kind asks.
    let root = scratch.join("agent-files");
    let _ = std::fs::create_dir_all(root.join("older"));
    for (path, age) in [("older/Invoice May.pdf", 500), ("Invoice June.pdf", 100), ("Invoice notes.txt", 10), ("invoice.cmd", 5), ("invoice.xyz", 1)] {
        if let Ok(f) = std::fs::File::create(root.join(path)) {
            let _ = f.set_modified(SystemTime::now() - Duration::from_secs(age * 60));
        }
    }
    let folder = root.to_string_lossy().to_string();
    let r = task(db, desk(), vec![
        ("find_files", json!({"folder": folder, "words": "invoice", "kind": "pdf"})),
        ("find_files", json!({"folder": folder, "words": "invoice"})),
        ("open_file", json!({"file": "@invoice.cmd"})),
        ("open_file", json!({"file": "@invoice.xyz"})),
    ], |v| if v.permission { Said::Always } else { Said::No });
    let next = task(db, desk(), vec![("find_files", json!({"folder": folder, "words": "invoice"}))], yes);
    let order = r.said(0).lines().filter(|l| l.starts_with('f')).map(|l| l.split(',').next().unwrap_or("").to_string()).collect::<Vec<_>>();
    add("agent_files", Some(order == ["f1 Invoice June.pdf", "f2 older\\Invoice May.pdf"] && r.said(1).contains("5 found") && r.cards.len() == 2 && r.cards[0].permission && !r.ok(2) && !r.ok(3) && next.cards.is_empty() && next.ok(0)),
        format!("{order:?}; cards {:?}; script: {:?}; questions in the next task after \"always\": {}", r.cards.iter().map(|c| &c.note).collect::<Vec<_>>(), r.said(2), next.cards.len()));

    // Really opening something found: a folder of the test's own in File Explorer, only with --real-apps (owner's OK).
    if std::env::args().any(|a| a == "--real-apps") {
        const NAME: &str = "EsyPilot opens this";
        let _ = std::fs::create_dir_all(root.join(NAME));
        let shown = || wins::list().into_iter().find(|w| w.title.contains(NAME));
        let before = shown().is_some();
        let r = task(db, desk(), vec![("find_files", json!({"folder": folder, "words": NAME})), ("open_file", json!({"file": format!("@{NAME}")}))], yes);
        let until = Instant::now() + Duration::from_secs(10); // File Explorer shows its title a moment after its window
        while shown().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        let opened = shown();
        add("agent_open_file", Some(!before && r.end == State::Done && opened.is_some()), format!("{:?}: {:?}; window shown {}", r.end, r.said(1), opened.is_some()));
        if let Some(w) = opened.filter(|_| !before) {
            close(w.hwnd);
        }
    } else {
        add("agent_open_file", None, "not requested (add --real-apps / measure.ps1 -RealApps)".into());
    }

    // A cell in Excel: Excel shows what UI Automation sets without entering it, so the total is what proves it.
    let excel = std::env::args().any(|a| a == "--real-apps") && apps::running("excel.exe").is_empty() && apps::app_paths().iter().any(|a| a.name.eq_ignore_ascii_case("excel"));
    if excel && std::fs::write(root.join("EsyPilot hours.csv"), "Day,Hours,Note\r\nMonday,6.5,\r\nTuesday,8,\r\nTotal,=SUM(B2:B3),\r\n").is_ok() {
        let r = task(db, desk(), vec![
            ("find_files", json!({"folder": folder, "words": "EsyPilot hours"})),
            ("open_file", json!({"file": "@EsyPilot hours.csv"})),
            ("inspect_window", json!({"window": "@Its window is"})),
            ("set_text", json!({"control": "@\"B2\"", "text": "7.5"})),
            ("select_item", json!({"control": "@\"A1\""})),
            ("set_text", json!({"control": "@\"C1\"", "text": "Remark"})),
            ("set_text", json!({"control": "@\"Formula Bar\"", "text": "9"})),
            ("set_text", json!({"control": "@\"B3\"", "text": "=B2"})),
            ("inspect_window", json!({"window": "@Its window is"})),
            ("find_apps", json!({"name": "Excel"})),
            ("open_app", json!({"app": "@ Excel"})), // while it is open
        ], |v| if v.note.contains("formula") { Said::No } else { Said::Yes });
        let now = |s: &str| r.said(8).lines().any(|l| l.contains(s));
        add("agent_excel_cell", Some(r.ok(3) && now("\"B2\" = \"7.5\"") && now("\"B4\" = \"15.5\"") && now("\"C1\" = \"Remark\"") && now("\"B3\" = \"8\"") && !r.ok(6) && !r.ok(7) && r.said(10).starts_with("Its window is")),
            format!("{:?}; opened {:?}; set {:?}, {:?}; formula bar {:?}; formula {:?}; opened again {:?}; cards {:?}; {} characters for the window; {:?}", r.end, r.said(1), r.said(3), r.said(5), r.said(6), r.said(7), r.said(10),
                r.cards.iter().map(|c| &c.note).collect::<Vec<_>>(), r.said(8).len(), r.said(8).lines().filter(|l| l.contains("data item")).take(12).collect::<Vec<_>>()));
        for p in apps::running("excel.exe") { // none ran before this test, and what it holds is the test's own file
            let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &p.to_string()]).output();
        }
    } else {
        add("agent_excel_cell", None, "not requested, or Excel is open or not installed".into());
    }

    // A real app: opened, allowed, read, pressed. The same one the suite opens already; left alone if it is open.
    let until = Instant::now() + Duration::from_secs(20);
    while !apps::running("CalculatorApp.exe").is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(250));
    }
    let calc = apps::installed().ok().and_then(|a| a.into_iter().find(|a| a.store && a.id.starts_with("Microsoft.WindowsCalculator")));
    match calc {
        Some(calc) if apps::running("CalculatorApp.exe").is_empty() => {
            let r = task(db, desk(), vec![
                ("find_apps", json!({"name": calc.name})),
                ("open_app", json!({"app": format!("@ {}", calc.name)})),
                ("inspect_window", json!({"window": "@Its window is"})),
                ("find_apps", json!({"name": calc.name})),
                ("open_app", json!({"app": format!("@ {}", calc.name)})), // Calculator opens a second window
            ], yes);
            let lines = r.said(2).lines().count();
            let second = r.said(4).starts_with("Its window is") && r.said(4) != r.said(1);
            add("agent_real_app", Some(r.end == State::Done && (0..5).all(|i| r.ok(i)) && second && r.cards.len() == 3 && [0, 2].iter().all(|&i| !r.cards[i].permission && r.cards[i].note.contains("You did not name")) && r.cards[1].permission && r.cards[1].note.contains(&calc.name) && lines > 20),
                format!("{:?}; cards {:?}; {lines} lines; {:?}; opened again {:?}", r.end, r.cards.iter().map(|c| &c.note).collect::<Vec<_>>(), r.said(1), r.said(4)));
            for _ in 0..2 {
                if let Some(w) = apps::wait_for_window(&calc, None, Duration::from_millis(500)) {
                    close(w.hwnd);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
        _ => add("agent_real_app", None, "Calculator is not installed or is still open, so the test leaves it alone".into()),
    }

    // What is kept for 30 days holds none of the window's or the files' texts.
    let saved: String = {
        let db = db.lock().unwrap();
        ["SELECT what || ' ' || result FROM task_step", "SELECT what FROM task_approval", "SELECT detail FROM task"].iter().flat_map(|q| {
            db.prepare(q).and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()).unwrap_or_else(|e| vec![format!("unreadable: {e} Ada")])
        }).collect::<Vec<_>>().join("\n")
    };
    let found: Vec<&str> = ["Ada", "Mallory", "Grace", "Zoë", "Invoice", "Report.txt", title.as_str(), "fixture-secret"].into_iter().filter(|t| saved.contains(*t)).collect();
    add("agent_history_without_window_text", Some(found.is_empty() && saved.contains("Press Send in Windows PowerShell")), format!("found {found:?} in {} lines", saved.lines().count()));
    fx.close();
    checks
}

/// What happens while the agent cursor is still on its way to a control: after a stop nothing is done to that control,
/// and a yes no longer counts once the window has changed.
pub fn on_the_way(db: &Arc<Mutex<Connection>>, fx: &Fixture, cursor: &crate::overlay::Cursor) -> Vec<Test> {
    let provider = "tools-test";
    let _ = permits::grant_app(&db.lock().unwrap(), "powershell.exe", "", provider);
    // First, while the test window is still in front: a yes to keys, a click and a button.
    let title = wins::info(fx.hwnd).title;
    let h = fx.hwnd.0 as isize;
    let name = uia::call(Duration::from_secs(5), move |u| {
        let s = snapshot::take(u, h)?;
        let (_, sel) = s.by_automation_id("name").ok_or(crate::automation::error::ToolError::NotFound("name".into()))?;
        Ok(unsafe { snapshot::find_again(u, sel)?.0.CurrentNativeWindowHandle()? }.0 as isize)
    }).unwrap_or(0);
    let mut d = Desk::new(db.clone(), provider, "Google").for_test_windows(&[fx.pid]);
    let run = |d: &mut Desk, name: &str, args: Value, card: Option<&Card>| match d.act(&ToolCall { id: "1".into(), name: name.into(), args: Ok(args) }, card, &mut || ()) {
        Outcome::Done { content, .. } | Outcome::Unclear { content, .. } | Outcome::Failed { content, .. } => content,
        Outcome::Touched { short } => short,
        Outcome::Behind { app } => format!("behind: {app}"),
        Outcome::Again { short, .. } | Outcome::Ends { short, .. } => short,
    };
    let find = |text: &str, what: &str| text.lines().find(|l| l.contains(what)).and_then(|l| l.split(' ').next()).unwrap_or("none").to_string();
    let window = find(&run(&mut d, "list_windows", json!({}), None), &title);
    let look = run(&mut d, "inspect_window", json!({"window": window}), None);
    fx.command("status Waiting");
    std::thread::sleep(Duration::from_millis(400));
    let mut said = Vec::new();
    for (i, (tool, args)) in [
        ("press_keys", json!({"control": find(&look, "edit \"Name\""), "keys": "Delete", "expect": "x"})),
        ("click_at", json!({"control": find(&look, "button \"Apply\""), "expect": "Applied"})),
        ("press_button", json!({"control": find(&look, "button \"Send\""), "expect": "Pressed Send"})),
    ].into_iter().enumerate() {
        let Check::Ask(card) = d.check(&ToolCall { id: "1".into(), name: tool.into(), args: Ok(args.clone()) }) else {
            said.push((tool, "did not ask".to_string(), false));
            continue;
        };
        cursor.move_to(40, 40);
        cursor.wait_settled(Duration::from_secs(2));
        let c = cursor.clone();
        let other = std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(10);
            while c.settled() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(2));
            }
            let text = windows::core::HSTRING::from(format!("Mallory {i}"));
            unsafe { windows::Win32::UI::WindowsAndMessaging::SendMessageW(wins::hwnd(name), windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT, None, Some(windows::Win32::Foundation::LPARAM(text.as_ptr() as isize))) };
            !c.settled()
        });
        let outcome = run(&mut d, tool, args, Some(&card));
        said.push((tool, outcome, other.join().unwrap_or(false)));
    }
    let status = holds(fx, "status");
    let refused = said.iter().all(|(_, o, changed)| *changed && o.contains("changed after you approved"));
    let yes = Test { name: "agent_yes_refused_while_the_cursor_travels", pass: Some(refused && said.len() == 3 && status == "Waiting"), detail: format!("{said:?}; status {status:?}") };

    let calls = vec![
        ("list_windows", json!({})),
        ("inspect_window", json!({"window": format!("@\"{title}\"")})),
        ("set_text", json!({"control": "@edit \"Name\"", "text": "never"})),
    ];
    cursor.hide();
    std::thread::sleep(Duration::from_millis(100));
    let (before, c) = (holds(fx, "name"), cursor.clone());
    let watcher = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(20);
        while c.settled() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        !c.settled() && stop_current()
    });
    let r = task(db, Desk::new(db.clone(), provider, "Google").for_test_windows(&[fx.pid]), calls, |_| Said::Yes);
    let stopped = watcher.join().unwrap_or(false);
    let now = holds(fx, "name");
    std::thread::sleep(Duration::from_millis(600));
    let gone = cursor.tip().is_none();
    vec![yes, Test { name: "agent_stopped_before_the_cursor_arrives", pass: Some(stopped && r.end == State::Cancelled && now == before && gone), detail: format!("stopped on its way {stopped}; {:?}; field {before:?}, then {now:?}; cursor hidden {gone}", r.end) }]
}

/// While Windows refuses to bring a window forward, typing into it is not started and the person is asked instead.
pub fn behind(db: &Arc<Mutex<Connection>>, windows: [&Fixture; 2]) -> Test {
    let provider = "tools-test";
    let front = crate::automation::input::front();
    let back = if windows[0].hwnd == front { windows[1] } else { windows[0] };
    let _ = permits::grant_app(&db.lock().unwrap(), "powershell.exe", "", provider);
    let desk = Desk::new(db.clone(), provider, "Google").for_test_windows(&[back.pid]);
    let calls = vec![
        ("list_windows", json!({})),
        ("inspect_window", json!({"window": format!("@\"{}\"", wins::info(back.hwnd).title)})),
        ("type_text", json!({"control": "@edit \"Name\"", "text": "never"})),
    ];
    // The person would click the window and then Continue; the test stops the task instead.
    let r = task(db, desk, calls, |_| {
        stop_current();
        Said::Yes
    });
    let now = holds(back, "name");
    let asked = r.cards.iter().any(|c| c.state == State::Paused && c.note.contains("behind another window"));
    Test { name: "agent_waits_when_windows_refuses", pass: Some(asked && now.is_empty()), detail: format!("{:?}: {:?}; field {now:?}", r.end, r.cards.iter().map(|c| &c.note).collect::<Vec<_>>()) }
}
