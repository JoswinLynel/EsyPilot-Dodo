//! `esypilot.exe --automation-test <out.json>`: the automation checks against the fixture window, run inside the
//! running app so EsyPilot's own windows can be watched while other apps are driven. Writes results and quits.
//! Each Milestone 2 step adds its checks here.
use super::fixture::Fixture;
use super::{apps, files, input, ocr, permits, snapshot, tools, uia, windows};
use super::error::ToolError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::os::windows::process::CommandExt;
use tauri::Manager;
use crate::selftest::{finish, Check};
use std::path::PathBuf;
use std::time::Instant;

/// The swallowed-move check's counts, from its helper thread: marked moves seen by the mouse hook, and by Raw Input.
static SWALLOWED: std::sync::Mutex<[u64; 2]> = std::sync::Mutex::new([0, 0]);
use tauri::AppHandle;
use ::windows::Win32::Foundation::{LPARAM, WPARAM};
use ::windows::Win32::UI::Accessibility::TreeScope_Descendants;
use ::windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, PostMessageW, IsHungAppWindow, SendMessageTimeoutW, ShowWindow, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOW, WM_CLOSE, WM_NULL};

pub fn run(app: AppHandle, out: PathBuf) {
    std::thread::spawn(move || {
        let _ = unsafe { ::windows::Win32::System::Com::CoInitializeEx(None, ::windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let scratch = out.parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let mut checks = Vec::new();
        macro_rules! add {
            ($name:expr, $pass:expr, $detail:expr) => {{
                let (name, pass, detail): (&'static str, Option<bool>, String) = ($name, $pass, $detail);
                info!("automation-test {name}: {pass:?} {detail}");
                checks.push(Check { name, pass, detail });
            }};
        }

        // Step 1: the fixture starts, is found by the process id it reports, and closes by itself.
        let t = Instant::now();
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let shown = unsafe { IsWindowVisible(fx.hwnd).as_bool() };
                add!("fixture_starts", Some(shown), format!("process {}, window {:?} shown {shown}, ready in {} ms", fx.pid, fx.hwnd.0, t.elapsed().as_millis()));
                let pid = fx.pid;
                let closed = fx.close();
                add!("fixture_closes", Some(closed), format!("process {pid} {}", if closed { "ended after its window closed" } else { "had to be stopped" }));
            }
            Err(e) => add!("fixture_starts", Some(false), e),
        }

        // Step 11: what UI Automation adds to EsyPilot's own memory at idle (target: no more than 15 MB private working
        // set). The fixture is started first, so only the first snapshot (UIA client, worker pool, cache) is measured.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let settle = |secs: u64| { std::thread::sleep(std::time::Duration::from_secs(secs)); median_mb((0..5).map(|_| { std::thread::sleep(std::time::Duration::from_millis(500)); own_private_ws() }).collect()) };
                let before = settle(6);
                let h = fx.hwnd.0 as isize;
                let snap = uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h)).map(|s| s.nodes.len());
                let after = settle(5);
                add!("uia_memory_at_idle", Some(snap.is_ok() && after - before <= 15.0),
                    format!("EsyPilot's own private working set {before:.1} MB before UI Automation, {after:.1} MB after one snapshot ({snap:?} elements) and 5 s idle: +{:.1} MB (target 15)", after - before));
                fx.close();
            }
            Err(e) => add!("uia_memory_at_idle", Some(false), e),
        }

        // Step 2: window enumeration.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let all = windows::list();
                let mine = all.iter().find(|w| w.pid == fx.pid);
                add!("windows_finds_fixture_by_process", Some(mine.is_some_and(|w| w.hwnd == fx.hwnd.0 as isize && !w.elevated && w.image.to_lowercase().ends_with("powershell.exe"))),
                    format!("{} windows listed, {} elevated; fixture: {:?}", all.len(), all.iter().filter(|w| w.elevated).count(),
                        mine.map(|w| (w.title.clone(), w.class.clone(), w.elevated, w.image.rsplit('\\').next().unwrap_or("").to_string()))));
                let own: Vec<_> = all.iter().filter(|w| w.pid == std::process::id()).collect();
                let ours_exist = ["main", "dodo"].iter().filter(|l| app.get_webview_window(l).is_some()).count();
                add!("windows_leaves_out_esypilot", Some(own.is_empty() && ours_exist > 0), format!("{ours_exist} EsyPilot windows open, {} listed", own.len()));
                unsafe { let _ = ShowWindow(fx.hwnd, SW_HIDE); }
                std::thread::sleep(std::time::Duration::from_millis(300));
                let hidden_listed = windows::list().iter().any(|w| w.pid == fx.pid);
                unsafe { let _ = ShowWindow(fx.hwnd, SW_SHOW); }
                std::thread::sleep(std::time::Duration::from_millis(300));
                let back = windows::list().iter().any(|w| w.pid == fx.pid);
                add!("windows_skips_hidden", Some(!hidden_listed && back), format!("hidden fixture listed {hidden_listed}; shown again listed {back}"));
                fx.close();
            }
            Err(e) => add!("windows_finds_fixture_by_process", Some(false), e),
        }

        // Step 3: apps on Start, finding by name, launching a Store app, focusing windows.
        match apps::installed() {
            Ok(all) => {
                let start = all.iter().filter(|a| a.from_start).count();
                let shell = std::process::Command::new("powershell.exe")
                    .args(["-NoProfile", "-Command", "(New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items().Count"])
                    .creation_flags(0x0800_0000).output().ok()
                    .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<usize>().ok());
                add!("apps_match_start_menu", Some(shell == Some(start)),
                    format!("{start} on Start ({} Store apps), {} more from App Paths; the Shell's own count {shell:?}", all.iter().filter(|a| a.store).count(), all.len() - start));
                let calc = apps::find(&all, "calculator").first().map(|a| (*a).clone());
                add!("apps_find_by_name", Some(calc.as_ref().is_some_and(|c| c.store && c.id.starts_with("Microsoft.WindowsCalculator"))),
                    format!("first match for \"calculator\": {:?}", calc.as_ref().map(|c| (&c.name, &c.id))));
                match calc {
                    Some(_) if !apps::running("CalculatorApp.exe").is_empty() =>
                        add!("apps_launch_store_app", None, "Calculator is already open, so the test leaves it alone".into()),
                    Some(calc) => {
                        let t = Instant::now();
                        match apps::launch_and_show(&calc, std::time::Duration::from_secs(15)) {
                            Ok((w, by_itself)) => {
                                let ms = t.elapsed().as_millis();
                                add!("apps_launch_store_app", Some(true), format!("window {} of {} in front after {ms} ms ({}); app id {:?}",
                                    w.class, w.image.rsplit('\\').next().unwrap_or(""), if by_itself { "Windows put it there" } else { "EsyPilot brought it forward" },
                                    apps::window_app_id(windows::hwnd(w.hwnd))));
                                {
                                    unsafe { let _ = PostMessageW(Some(windows::hwnd(w.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                                    let deadline = Instant::now() + std::time::Duration::from_secs(10);
                                    let mut gone = false;
                                    while Instant::now() < deadline && !gone {
                                        std::thread::sleep(std::time::Duration::from_millis(200));
                                        gone = !windows::list().iter().any(|x| x.hwnd == w.hwnd);
                                    }
                                    let until = Instant::now() + std::time::Duration::from_secs(10);
                                    while Instant::now() < until && !apps::running("CalculatorApp.exe").is_empty() {
                                        std::thread::sleep(std::time::Duration::from_millis(250));
                                    }
                                    add!("apps_closes_what_it_started", Some(gone), format!("Calculator's window closed {gone}; its process ended within 10 s {} (Windows ends suspended Store apps itself; the test never stops them)", apps::running("CalculatorApp.exe").is_empty()));
                                }
                            }
                            Err(e) => add!("apps_launch_store_app", Some(false), e),
                        }
                    }
                    None => add!("apps_launch_store_app", None, "Calculator is not installed".into()),
                }
            }
            Err(e) => add!("apps_match_start_menu", Some(false), e),
        }
        match (Fixture::start(&scratch), Fixture::start(&scratch)) {
            (Ok(a), Ok(b)) => {
                let first = apps::focus_window(a.hwnd);
                let second = apps::focus_window(b.hwnd);
                let back = apps::focus_window(a.hwnd);
                add!("apps_focus_window", Some(first && second && back), format!("first fixture {first}, second {second}, first again {back}"));
                a.close();
                b.close();
            }
            (a, b) => add!("apps_focus_window", Some(false), format!("{:?} {:?}", a.err(), b.err())),
        }

        // Step 4: a hung app gives AppNotResponding in time, EsyPilot's own window keeps answering, a fresh worker
        // takes over.
        let main = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
        match (Fixture::start(&scratch), Fixture::start(&scratch), main) {
            (Ok(hung), Ok(well), Some(main)) => {
                let beating = Arc::new(AtomicBool::new(true));
                let b = beating.clone();
                let heart = std::thread::spawn(move || {
                    let (mut worst, mut missed, mut beats) = (0u128, 0, 0);
                    while b.load(Ordering::SeqCst) {
                        let t = Instant::now();
                        let mut r = 0usize;
                        let ok = unsafe { SendMessageTimeoutW(windows::hwnd(main), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut r)) }.0 != 0;
                        worst = worst.max(t.elapsed().as_millis());
                        beats += 1;
                        if !ok { missed += 1; }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    (worst, missed, beats)
                });
                // Automation ids come from the app itself (a window title would be answered by Windows).
                let name_of = |h: isize, ms: u64| uia::call(std::time::Duration::from_millis(ms), move |u| unsafe {
                    let all = u.ElementFromHandle(windows::hwnd(h))?.FindAll(TreeScope_Descendants, &u.CreateTrueCondition()?)?;
                    let mut ids = 0;
                    for i in 0..all.Length()? {
                        if !all.GetElement(i)?.CurrentAutomationId()?.is_empty() { ids += 1; }
                    }
                    Ok(format!("esypilot-fixture: {ids} automation ids"))
                });
                let (h1, h2) = (hung.hwnd.0 as isize, well.hwnd.0 as isize);
                let t = Instant::now();
                let warm = name_of(h1, 3000);
                add!("uia_reads_a_window", Some(warm.as_ref().is_ok_and(|n| n.starts_with("esypilot-fixture:"))), format!("{warm:?} in {} ms", t.elapsed().as_millis()));
                hung.command("hang");
                let until = Instant::now() + std::time::Duration::from_secs(8);
                while Instant::now() < until && !unsafe { IsHungAppWindow(hung.hwnd) }.as_bool() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                add!("fixture_hangs_on_request", Some(unsafe { IsHungAppWindow(hung.hwnd) }.as_bool()), "Windows reports the fixture's window as not responding".into());
                let (replaced_before, _) = uia::stats();
                let t = Instant::now();
                let r = name_of(h1, 1000);
                let ms1 = t.elapsed().as_millis();
                let (replaced_after, lost) = uia::stats();
                add!("uia_hung_app_times_out", Some(matches!(r, Err(ToolError::AppNotResponding(_))) && ms1 <= 1600),
                    format!("{r:?} after {ms1} ms (deadline 1000 + 500 ms); workers replaced {}, lost still running {lost}", replaced_after - replaced_before));
                let t = Instant::now();
                let r2 = name_of(h2, 3000);
                add!("uia_fresh_worker_serves_next_call", Some(r2.as_ref().is_ok_and(|n| n.starts_with("esypilot-fixture:"))), format!("{r2:?} in {} ms", t.elapsed().as_millis()));
                let t = Instant::now();
                let r3 = name_of(h1, 4000);
                add!("uia_own_timeout_on_hung_app", Some(matches!(r3, Err(ToolError::AppNotResponding(_)))),
                    format!("{r3:?} after {} ms with a 4000 ms deadline (UI Automation's connection timeout is {} ms)", t.elapsed().as_millis(), uia::CONNECTION_TIMEOUT_MS));
                beating.store(false, Ordering::SeqCst);
                let (worst, missed, beats) = heart.join().unwrap_or((u128::MAX, -1, 0));
                add!("uia_esypilot_keeps_answering", Some(missed == 0 && worst < 250), format!("main window answered {beats} pings, missed {missed}, slowest {worst} ms"));
                std::thread::sleep(std::time::Duration::from_millis(2500));
                add!("uia_lost_workers_finish", Some(uia::stats().1 == 0), format!("lost workers still running after 2.5 s: {}", uia::stats().1));
                well.close();
                drop(hung); // still hung for about 25 s: the test stops the process it started
            }
            (a, b, m) => add!("uia_reads_a_window", Some(false), format!("{:?} {:?} main window {:?}", a.err(), b.err(), m)),
        }

        // Step 5: snapshots, element ids, finding elements again.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let h = fx.hwnd.0 as isize;
                let snap = |h: isize| uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h));
                match snap(h) {
                    Ok(s) => {
                        let _ = std::fs::write(scratch.join("fixture-snapshot.json"), serde_json::to_string_pretty(&s).unwrap_or_default());
                        let want = [("name", "edit", "value"), ("notes", "edit", "value"), ("fixed", "edit", "value"), ("apply", "button", "invoke"),
                            ("unavailable", "button", "invoke"), ("open_dialog", "button", "invoke"), ("remember", "check box", "toggle"),
                            ("small", "radio button", "select"), ("colour", "list", ""), ("size", "combo box", "value"), ("tree", "tree", ""),
                            ("tabs", "tab", ""), ("risk_send", "button", "invoke"), ("risk_löschen", "button", "invoke"), ("rebuilt_button", "button", "invoke"), ("status", "text", "")];
                        let missing: Vec<String> = want.iter().filter(|(aid, role, pat)| !s.by_automation_id(aid).is_some_and(|(n, _)| n.role == *role && (pat.is_empty() || n.patterns.contains(pat))))
                            .map(|(aid, role, pat)| format!("{aid} ({role}, {pat}): {:?}", s.by_automation_id(aid).map(|(n, _)| (n.role, &n.patterns)))).collect();
                        add!("snapshot_has_every_control", Some(missing.is_empty()), format!("{} kept of {} seen, truncated {}, {} ms; wrong or missing: {missing:?}", s.nodes.len(), s.seen, s.truncated, s.ms));
                        let disabled = s.by_automation_id("unavailable").is_some_and(|(n, _)| !n.enabled);
                        let named = s.by_automation_id("risk_löschen").map(|(n, _)| n.name.clone());
                        let fixed = s.by_automation_id("fixed").and_then(|(n, _)| n.value.clone());
                        add!("snapshot_reads_state_and_text", Some(disabled && named.as_deref() == Some("Löschen") && fixed.as_deref() == Some("This text cannot be changed")),
                            format!("Unavailable disabled {disabled}; German button {named:?}; read-only box {fixed:?}"));
                        let json = serde_json::to_string(&s).unwrap_or_default();
                        let pw = s.by_automation_id("secret").map(|(n, _)| (n.password, n.value.clone()));
                        add!("snapshot_never_reads_passwords", Some(!json.contains("fixture-secret") && pw == Some((true, None))), format!("password field {pw:?}; secret in the snapshot {}", json.contains("fixture-secret")));
                        let ids_ok = s.nodes.iter().enumerate().all(|(i, n)| n.id == format!("e{}", i + 1));
                        add!("snapshot_ids_in_order", Some(ids_ok && s.selectors.len() == s.nodes.len()), format!("{} ids e1..e{}", s.nodes.len(), s.nodes.len()));
                        let mut times: Vec<u128> = (0..5).filter_map(|_| snap(h).ok().map(|s| s.ms)).collect();
                        times.sort();
                        add!("snapshot_time", Some(times.len() == 5 && times[2] < 300), format!("5 snapshots of the fixture: median {} ms, range {:?} to {:?} ms (target under 300)", times.get(2).copied().unwrap_or(0), times.first(), times.last()));
                        // Finding again: unchanged, rebuilt (new runtime id, same automation id), removed.
                        let again = |sel: snapshot::Selector| uia::call(std::time::Duration::from_secs(5), move |u| snapshot::find_again(u, &sel).map(|(_, by)| by));
                        let apply = s.by_automation_id("apply").map(|(_, sel)| sel.clone());
                        let rebuilt = s.by_automation_id("rebuilt_button").map(|(_, sel)| sel.clone());
                        if let (Some(apply), Some(rebuilt)) = (apply, rebuilt) {
                            let same = again(apply);
                            fx.command("rebuild");
                            std::thread::sleep(std::time::Duration::from_millis(600));
                            let after_rebuild = again(rebuilt.clone());
                            fx.command("remove");
                            std::thread::sleep(std::time::Duration::from_millis(600));
                            let after_remove = again(rebuilt);
                            add!("snapshot_finds_elements_again", Some(same == Ok(snapshot::FoundBy::RuntimeId) && after_rebuild == Ok(snapshot::FoundBy::Selector)),
                                format!("unchanged button: {same:?}; rebuilt button: {after_rebuild:?}"));
                            add!("snapshot_stale_when_gone", Some(matches!(after_remove, Err(ToolError::Stale(_)))), format!("removed button: {after_remove:?}"));
                        }
                    }
                    Err(e) => add!("snapshot_has_every_control", Some(false), format!("{e:?}")),
                }
                fx.close();
            }
            Err(e) => add!("snapshot_has_every_control", Some(false), e),
        }

        // Step 6: the control tools on the fixture, with read-back; the risk gate; permissions.
        let permits = {
            let st = app.state::<crate::Shared>();
            let db = st.db.lock().unwrap();
            let _ = permits::grant_app(&db, "powershell.exe", "", ""); // the fixture runs as powershell.exe, in this test's own data folder
            let _ = permits::grant_folder(&db, &scratch, false, "");
            permits::Permits::load(&db, "")
        };
        *crate::ARRIVALS.lock().unwrap() = Some(Vec::new());
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let h = fx.hwnd.0 as isize;
                match uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h)) {
                    Ok(s) => {
                        let sel = |aid: &str| s.by_automation_id(aid).map(|(_, x)| x.clone()).unwrap_or_else(|| panic!("fixture control {aid} missing"));
                        let item = |name: &str| s.nodes.iter().position(|n| n.name == name && (n.role == "list item" || n.role == "tree item")).map(|i| s.selectors[i].clone());
                        let act = |x: &snapshot::Selector, a: tools::Action| tools::act(&permits, x, a, None);
                        let status = sel("status");
                        let r1 = act(&sel("name"), tools::Action::SetText("Ada Lovelace".into()));
                        let uni = "Zoë – 東京 🙂";
                        let r2 = act(&sel("notes"), tools::Action::SetText(uni.into()));
                        add!("tool_set_text_reads_back", Some(r1.as_ref().is_ok_and(|d| d.verified) && r2.as_ref().is_ok_and(|d| d.verified && d.observed == uni)), format!("{r1:?}; Unicode: {r2:?}"));
                        let ro = act(&sel("fixed"), tools::Action::SetText("x".into()));
                        let pw = act(&sel("secret"), tools::Action::SetText("x".into()));
                        let off = act(&sel("unavailable"), tools::Action::Invoke(tools::Expect::Nothing));
                        add!("tool_refuses_read_only_disabled_password", Some(matches!(ro, Err(ToolError::Disabled(_))) && matches!(pw, Err(ToolError::PasswordField(_))) && matches!(off, Err(ToolError::Disabled(_)))),
                            format!("read-only: {ro:?}; password: {pw:?}; disabled button: {off:?}"));
                        let r = act(&sel("apply"), tools::Action::Invoke(tools::Expect::TextChanges(status.clone())));
                        add!("tool_invoke_verified", Some(r.as_ref().is_ok_and(|d| d.verified && d.observed == "Applied 1")), format!("{r:?}"));
                        let on = act(&sel("remember"), tools::Action::Toggle(true));
                        let off = act(&sel("remember"), tools::Action::Toggle(false));
                        add!("tool_toggle_verified", Some(on.as_ref().is_ok_and(|d| d.verified) && off.as_ref().is_ok_and(|d| d.verified)), format!("on: {on:?}; off: {off:?}"));
                        let radio = act(&sel("large"), tools::Action::Select);
                        let blue = item("Blue").map(|x| act(&x, tools::Action::Select));
                        add!("tool_select_verified", Some(radio.as_ref().is_ok_and(|d| d.verified) && blue.as_ref().is_some_and(|b| b.as_ref().is_ok_and(|d| d.verified))), format!("radio: {radio:?}; list item: {blue:?}"));
                        // WinForms (.NET Framework) tree nodes come through without names; the first expandable node is "Documents".
                        let docs = s.nodes.iter().position(|n| n.role == "tree" && n.depth > 1 && n.patterns.contains(&"expand")).map(|i| s.selectors[i].clone());
                        let open = docs.as_ref().map(|x| act(x, tools::Action::Expand(true)));
                        let shut = docs.as_ref().map(|x| act(x, tools::Action::Expand(false)));
                        add!("tool_expand_collapse_verified", Some(open.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| d.verified)) && shut.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|d| d.verified))), format!("expand: {open:?}; collapse: {shut:?}"));
                        let menu = tools::navigate_menu(&permits, h, vec!["File".into(), "Recent".into(), "Report.txt".into()], tools::Expect::TextChanges(status.clone()), None);
                        add!("tool_navigate_menu_verified", Some(menu.as_ref().is_ok_and(|d| d.verified && d.observed.ends_with("Opened Report.txt"))), format!("{menu:?}"));
                        let f = act(&sel("name"), tools::Action::Focus);
                        let which = tools::focused_control(fx.pid);
                        add!("tool_focus_and_focused_control", Some(f.as_ref().is_ok_and(|d| d.verified) && which.as_ref().is_ok_and(|w| w.2 == "name")), format!("{f:?}; focused: {which:?}"));
                        let read = act(&sel("notes"), tools::Action::Read);
                        add!("tool_read_text", Some(read.as_ref().is_ok_and(|d| d.observed == uni)), format!("{read:?}"));
                        let mut refused = Vec::new();
                        for aid in ["risk_send", "risk_delete", "risk_submit", "risk_envoyer", "risk_löschen", "risk_senden"] {
                            refused.push((aid, matches!(act(&sel(aid), tools::Action::Invoke(tools::Expect::Nothing)), Err(ToolError::Denied(_)))));
                        }
                        let after = act(&status, tools::Action::Read).map(|d| d.observed);
                        add!("tool_consequential_refused_without_approval", Some(refused.iter().all(|r| r.1) && !after.as_ref().is_ok_and(|t| t.starts_with("Pressed"))),
                            format!("refused: {refused:?}; status afterwards {after:?}"));
                        let dialog = act(&sel("open_dialog"), tools::Action::Invoke(tools::Expect::WindowAppears));
                        let closed = windows::of_process(fx.pid).into_iter().find(|w| w.title == "Fixture dialog").map(|w| {
                            let h = w.hwnd;
                            let ok = uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h)).ok().and_then(|d| d.by_automation_id("dialog_ok").map(|(_, x)| x.clone()));
                            ok.map(|x| act(&x, tools::Action::Invoke(tools::Expect::Gone)))
                        });
                        add!("tool_dialog_opens_and_closes", Some(dialog.as_ref().is_ok_and(|d| d.verified) && matches!(closed, Some(Some(Ok(ref d))) if d.verified)), format!("open: {dialog:?}; OK pressed: {closed:?}"));
                        let none = tools::act(&permits::Permits::default(), &sel("apply"), tools::Action::Invoke(tools::Expect::Nothing), None);
                        add!("tool_needs_app_permission", Some(matches!(none, Err(ToolError::Denied(_)))), format!("with nothing granted: {none:?}"));
                    }
                    Err(e) => add!("tool_set_text_reads_back", Some(false), format!("{e:?}")),
                }
                if let Some(c) = app.state::<crate::Shared>().cursor.clone() { c.hide(); }
                fx.close();
            }
            Err(e) => add!("tool_set_text_reads_back", Some(false), e),
        }

        // Step 7: keyboard and mouse fallbacks with the foreground guard.
        let person_before = crate::keyhook::PERSON.load(Ordering::Relaxed);
        // The window typed into, `a`, starts last and so is in front: Windows may refuse to bring it there later (D-050).
        match (Fixture::start(&scratch), Fixture::start(&scratch)) {
            (Ok(b), Ok(a)) => {
                let take = |h: isize| uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h));
                match (take(a.hwnd.0 as isize), take(b.hwnd.0 as isize)) {
                    (Ok(sa), Ok(sb)) => {
                        let sel = |s: &snapshot::Snapshot, aid: &str| s.by_automation_id(aid).map(|(_, x)| x.clone()).unwrap();
                        let text = "Hello, Zoë – 東京 🙂";
                        let t1 = input::type_text(&permits, &sel(&sa, "name"), text, None);
                        add!("keys_type_unicode_reads_back", Some(t1.as_ref().is_ok_and(|d| d.verified && d.observed == text)), format!("{t1:?}"));
                        let k = input::press_keys(&permits, &sel(&sa, "name"), "Shift+Home", None);
                        let t2 = input::type_text(&permits, &sel(&sa, "name"), "X", None);
                        add!("keys_chord_then_type", Some(k.is_ok() && t2.as_ref().is_ok_and(|d| d.observed == "X")), format!("Shift+Home: {k:?}; then typing X: {t2:?}"));
                        let multi = "line one\nline two";
                        let t3 = input::type_text(&permits, &sel(&sa, "notes"), multi, None);
                        add!("keys_type_line_breaks", Some(t3.as_ref().is_ok_and(|d| d.verified)), format!("{t3:?}"));
                        let pw = input::type_text(&permits, &sel(&sa, "secret"), "x", None);
                        let enter = input::press_keys(&permits, &sel(&sa, "risk_send"), "Enter", None);
                        add!("keys_refuse_password_and_enter_on_send", Some(matches!(pw, Err(ToolError::PasswordField(_))) && matches!(enter, Err(ToolError::Denied(_)))), format!("password: {pw:?}; Enter on Send: {enter:?}"));
                        // The input gate (Milestone 2 review): the test changes the foreground window, or the focus inside the
                        // target, while typing, and checks that nothing reaches anywhere but the target.
                        let read = |x: &snapshot::Selector| tools::act(&permits, x, tools::Action::Read, None).map(|d| d.observed).unwrap_or_default();
                        // Empties a field and waits until it reads back empty: keys still queued by the diagnostic, which types
                        // the old way, can arrive after a first clear.
                        let clear = |x: &snapshot::Selector| {
                            for _ in 0..20 {
                                let _ = tools::act(&permits, x, tools::Action::SetText(String::new()), None);
                                std::thread::sleep(std::time::Duration::from_millis(50));
                                if tools::act(&permits, x, tools::Action::Read, None).is_ok_and(|d| d.observed.is_empty()) {
                                    return;
                                }
                            }
                        };
                        let digits: String = "0123456789".repeat(200);
                        // Runs `then` once at least 20 characters have arrived in `x`, so the change lands mid-text.
                        let when_typing = |x: snapshot::Selector, then: Box<dyn FnOnce() -> bool + Send>| std::thread::spawn(move || {
                            let until = Instant::now() + std::time::Duration::from_secs(8);
                            while Instant::now() < until {
                                let t = x.clone();
                                let typed = uia::call(std::time::Duration::from_secs(2), move |u| unsafe { snapshot::find_again(u, &t).map(|(e, _)| tools::text_of(&e)) }).unwrap_or_default();
                                if typed.len() >= 20 {
                                    return then();
                                }
                                std::thread::sleep(std::time::Duration::from_millis(5));
                            }
                            false
                        });
                        let bh = b.hwnd.0 as isize;
                        let (a_notes, a_name, b_name, b_notes) = (sel(&sa, "notes"), sel(&sa, "name"), sel(&sb, "name"), sel(&sb, "notes"));
                        // One trial: while typing into the first fixture's notes, the second fixture is brought forward.
                        let switch_trial = |observe: bool| {
                            for x in [&a_notes, &b_name, &b_notes] { clear(x); }
                            let switcher = when_typing(a_notes.clone(), Box::new(move || apps::focus_window(windows::hwnd(bh))));
                            let (r, c) = input::type_text_with(&permits, &a_notes, &digits, observe, std::time::Duration::from_millis(2), None);
                            let switched = switcher.join().unwrap_or(false);
                            let (in_a, in_b) = (read(&a_notes), read(&b_name) + &read(&b_notes));
                            (switched, r, c, in_a, in_b)
                        };
                        // Root cause, shown: with the gate only counting, keys sent while the first window was in front
                        // are still delivered to the second one. Up to five trials, until it happens.
                        let mut cause = String::from("not reproduced in 5 trials");
                        for k in 1..=5 {
                            let (switched, _, c, _, in_b) = switch_trial(true);
                            if switched && (c.elsewhere > 0 || !in_b.is_empty()) {
                                cause = format!("trial {k}: {} key presses were delivered after the second window came forward; {} characters reached it", c.elsewhere, in_b.chars().count());
                                break;
                            }
                        }
                        add!("diag_leak_without_gate", None, format!("gate counting only, not holding back: {cause}"));
                        // With the gate: ten trials, and not one character may reach the second window.
                        let (mut good, mut held, mut stopped_mid, mut lines) = (0, 0u64, 0, Vec::new());
                        for k in 1..=10 {
                            let (switched, r, c, in_a, in_b) = switch_trial(false);
                            let exact = in_a == digits[..(c.passed as usize).min(digits.len())];
                            let ok = switched && matches!(r, Err(ToolError::ForegroundChanged(ref m)) if m.contains("came to the front") || m.contains("switching windows")) && in_b.is_empty() && exact && c.elsewhere == 0;
                            good += ok as u32;
                            held += c.held;
                            stopped_mid += (c.held > 0) as u32;
                            if !ok || k == 1 {
                                lines.push(format!("trial {k}: switched {switched}, {} delivered, {} held back, target text exact {exact}, other window got {:?}, result {r:?}", c.passed, c.held, in_b));
                            }
                        }
                        add!("keys_no_leak_when_window_changes", Some(good == 10),
                            format!("{good} of 10 trials clean (other window got 0 characters, the target exactly what was delivered); typing stopped part-way in {stopped_mid} trials ({held} characters not sent); {}", lines.join("; ")));
                        // The focus moves to another field of the same window while typing: typing stops there too.
                        let (mut fgood, mut flines) = (0, Vec::new());
                        for k in 1..=3 {
                            for x in [&a_name, &a_notes] { clear(x); }
                            // Another field of the same window takes the focus mid-text, set through UI Automation (the
                            // fixture's own timer cannot fire while it is busy with typing).
                            let to = a_notes.clone();
                            let mover = when_typing(a_name.clone(), Box::new(move || uia::call(std::time::Duration::from_secs(2), move |u| unsafe { snapshot::find_again(u, &to).map(|(e, _)| e.SetFocus().is_ok()) }).unwrap_or(false)));
                            let (r, c) = input::type_text_with(&permits, &a_name, &digits, false, std::time::Duration::from_millis(2), None);
                            let asked = mover.join().unwrap_or(false);
                            // Where the focus really is afterwards (the call that moved it can report a timeout while the
                            // app is busy taking characters, yet still move it).
                            let tn = a_notes.clone();
                            let moved = uia::call(std::time::Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &tn).map(|(e, _)| e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool())) }).unwrap_or(false);
                            let _ = asked;
                            let (in_name, in_notes) = (read(&a_name), read(&a_notes));
                            let ok = moved && matches!(r, Err(ToolError::ForegroundChanged(ref m)) if m.contains("focus moved")) && in_notes.is_empty() && in_name == digits[..(c.passed as usize).min(digits.len())];
                            fgood += ok as u32;
                            if !ok || k == 1 {
                                let other = ::windows::Win32::Foundation::HWND(input::LAST_OTHER_FG.load(Ordering::Relaxed) as _);
                                let mut opid = 0u32;
                                let mut cls = [0u16; 64];
                                let cn = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetClassNameW(other, &mut cls) } as usize;
                                unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(other, Some(&mut opid)) };
                                if !other.0.is_null() { flines.push(format!("trial {k}: the window in front at the stop was {} (class {}, pid {opid}, owner {:?})", if other == b.hwnd { "the second fixture" } else if other == a.hwnd { "the target" } else { "another" }, String::from_utf16_lossy(&cls[..cn]), unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetWindow(other, ::windows::Win32::UI::WindowsAndMessaging::GW_OWNER) }.ok().map(|o| o == a.hwnd))); }
                                let fg = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                                let mut t = [0u16; 128];
                                let n = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(fg, &mut t) } as usize;
                                let mut pid = 0u32;
                                unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, Some(&mut pid)) };
                                let who = if fg == a.hwnd { "the target".to_string() } else if fg == b.hwnd { "the second fixture".to_string() } else { format!("another window (pid {pid}, title {} chars)", String::from_utf16_lossy(&t[..n]).chars().count()) };
                                flines.push(format!("trial {k}: focus moved by the test {moved}; {} delivered, {} held back, the typed field holds {} characters (exact {}), other field got {:?}, in front afterwards: {who}, result {r:?}",
                                    c.passed, c.held, in_name.chars().count(), in_name == digits[..(c.passed as usize).min(digits.len())], in_notes));
                            }
                        }
                        add!("keys_no_leak_when_focus_moves", Some(fgood == 3), format!("{fgood} of 3 trials clean; {}", flines.join("; ")));
                        // Review fix (D-033): input that is not EsyPilot's own stops typing at once. A separate program (this
                        // exe's --send-input helper) sends a key, then a click on the test window, while EsyPilot types, as
                        // the person or another program would. Three trials each.
                        let ah = a.hwnd.0 as isize;
                        let helper = |kind: &'static str| -> Box<dyn FnOnce() -> bool + Send> {
                            Box::new(move || std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--send-input", kind, &ah.to_string()])
                                .status().is_ok_and(|st| st.code() == Some(0)))
                        };
                        let last_run = || input::LAST_RUN.lock().map(|r| r.clone()).unwrap_or(None);
                        // The pointer rests on the test window's status line (a label) for the click, and is put back after.
                        let mut pointer_was = ::windows::Win32::Foundation::POINT::default();
                        let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pointer_was) };
                        let status_rect = sa.by_automation_id("status").map(|(n, _)| n.rect);
                        for (name, kind, words) in [("keys_stop_on_other_input_key", "key", "another program sent a key"), ("keys_stop_on_other_input_click", "click", "another program sent a mouse click")] {
                            if kind == "click" {
                                if let Some(r) = status_rect {
                                    let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::SetCursorPos(r[0] + 40, (r[1] + r[3]) / 2) };
                                }
                            }
                            let (mut good, mut lines) = (0, Vec::new());
                            for k in 1..=3 {
                                clear(&a_notes);
                                let h = when_typing(a_notes.clone(), helper(kind));
                                let (r, c) = input::type_text_with(&permits, &a_notes, &digits, false, std::time::Duration::from_millis(2), None);
                                let sent = h.join().unwrap_or(false);
                                let run = last_run();
                                let field = read(&a_notes);
                                let exact = field == digits[..(c.passed as usize).min(digits.len())];
                                let after = run.as_ref().map(|x| x.typed_after_stop);
                                let ok = sent && matches!(r, Err(ToolError::PersonActed(ref m)) if m.contains(words)) && exact && after.is_some_and(|n| n <= 1) && (c.passed as usize) < digits.len();
                                good += ok as u32;
                                if !ok || k == 1 {
                                    lines.push(format!("trial {k}: helper sent {sent}; {} of {} typed, {after:?} after the stop, reaction {:?} us, field exact {exact}; {}; result {r:?}",
                                        c.passed, digits.len(), run.as_ref().and_then(|x| x.reaction_us), run.as_ref().map(|x| x.seen.describe()).unwrap_or_default()));
                                }
                            }
                            add!(name, Some(good == 3), format!("{good} of 3 trials stopped by the helper's {kind} with at most 1 character after it; {}", lines.join("; ")));
                        }
                        let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::SetCursorPos(pointer_was.x, pointer_was.y) };
                        // Watcher failure: each watch is really switched off, the hooks (as Windows does with a hook that
                        // answers too slowly) and Raw Input (as when another part of the process takes it over).
                        // Mid-typing, the heartbeat must catch it and stop within two beats; before typing, nothing may be
                        // typed at all.
                        // The mouse hook alone (owner's mouse investigation, 21 December): it goes without EsyPilot being
                        // told, as Windows removes a slow hook. With no input the heartbeat must stop typing; with
                        // untagged pointer moves arriving without a device, as a touchpad's do, Raw Input must (D-034).
                        let switches: [(&str, &str, &str, fn(bool) -> bool, bool); 4] = [
                            ("watch_lost_stops_typing", "watch_missing_refuses_typing", "hooks", crate::keyhook::gate::hooks_off_for_test, false),
                            ("watch_raw_lost_stops_typing", "watch_raw_missing_refuses_typing", "Raw Input", crate::keyhook::gate::raw_off_for_test, false),
                            ("watch_mouse_hook_lost_stops_typing", "watch_mouse_hook_missing_refuses_typing", "the mouse hook", crate::keyhook::gate::mouse_hook_off_for_test, false),
                            ("mouse_hook_lost_unnamed_moves_stop_typing", "", "the mouse hook", crate::keyhook::gate::mouse_hook_off_for_test, true),
                        ];
                        for (lost_name, missing_name, what, switch, moves) in switches {
                            let removed_at = std::sync::Arc::new(std::sync::Mutex::new((0u64, 0u64)));
                            let (mut wgood, mut wlines) = (0, Vec::new());
                            for k in 1..=3 {
                                clear(&a_notes);
                                let at = removed_at.clone();
                                let h = when_typing(a_notes.clone(), Box::new(move || {
                                    let ok = switch(true);
                                    *at.lock().unwrap() = (crate::keyhook::gate::now_us(), crate::keyhook::gate::typed_so_far());
                                    if moves {
                                        for _ in 0..15 {
                                            crate::keyhook::gate::send_mouse(0);
                                            std::thread::sleep(std::time::Duration::from_millis(20));
                                        }
                                    }
                                    ok
                                }));
                                let (r, c) = input::type_text_with(&permits, &a_notes, &digits, false, std::time::Duration::from_millis(2), None);
                                let off = h.join().unwrap_or(false);
                                let restored = switch(false);
                                let (t_off, typed_off) = *removed_at.lock().unwrap();
                                let run = last_run();
                                let ms = run.as_ref().map(|x| x.stop_at_us.saturating_sub(t_off) as f64 / 1000.0);
                                let field = read(&a_notes);
                                let exact = field == digits[..(c.passed as usize).min(digits.len())];
                                let limit = 2.0 * crate::keyhook::gate::HEARTBEAT.as_millis() as f64 + 20.0;
                                let right = match &r {
                                    Err(ToolError::PersonActed(m)) => moves && m.contains("the mouse moved"),
                                    Err(ToolError::CannotWatch(_)) => !moves,
                                    _ => false,
                                };
                                let ok = off && restored && right && exact && ms.is_some_and(|m| m <= limit);
                                wgood += ok as u32;
                                if !ok || k == 1 {
                                    wlines.push(format!("trial {k}: {what} off {off}, back {restored}; stopped {ms:?} ms after (limit {limit} ms), {} characters typed after it; field exact {exact}; result {}{}",
                                        c.passed.saturating_sub(typed_off), match &r { Ok(_) => "typed to the end".to_string(), Err(e) => format!("{e:?}") },
                                        if moves { format!("; untagged pointer moves sent after the removal; seen during the typing: {}", run.as_ref().map(|x| x.seen.describe()).unwrap_or_default()) } else { String::new() }));
                                }
                            }
                            add!(lost_name, Some(wgood == 3), format!("{wgood} of 3 trials; {}", wlines.join("; ")));
                            if missing_name.is_empty() {
                                continue;
                            }
                            clear(&a_notes);
                            let off = switch(true);
                            let refused = input::type_text(&permits, &a_notes, "abc", None);
                            let restored = switch(false);
                            let field = read(&a_notes);
                            let again = input::type_text(&permits, &a_notes, "ok", None);
                            add!(missing_name, Some(off && restored && matches!(refused, Err(ToolError::CannotWatch(_))) && field.is_empty() && again.as_ref().is_ok_and(|d| d.verified)),
                                format!("{what} off {off}: {refused:?}; the field held {field:?}; {what} back {restored}, then typing: {again:?}"));
                        }
                        add!("watch_raw_input_registered", Some(crate::keyhook::gate::raw_ready()), format!("Raw Input delivered to EsyPilot's watch window for keyboard and mouse: {}", crate::keyhook::gate::raw_ready()));
                        // Owner's mouse investigation (21 December): can EsyPilot's own pointer moves be told apart from
                        // anyone else's in each watcher? EsyPilot sends moves carrying its tag, its heartbeat value, and
                        // nothing (as another program would), and both watchers' records are read back.
                        {
                            use crate::keyhook::gate;
                            gate::trace_start_all();
                            let sent = [gate::TAG, gate::PROBE, 0].map(|x| { let ok = gate::send_mouse(x); std::thread::sleep(std::time::Duration::from_millis(100)); ok });
                            let evs = gate::trace_stop();
                            let mut ok = sent.iter().all(|&s| s);
                            let mut lines = Vec::new();
                            for (x, name) in [(gate::TAG, "EsyPilot's tag"), (gate::PROBE, "heartbeat"), (0, "no tag")] {
                                let hook: Vec<&gate::Ev> = evs.iter().filter(|e| e.by == "mouse hook" && e.kind == "move" && e.extra == x).collect();
                                let raw: Vec<&gate::Ev> = evs.iter().filter(|e| e.by.starts_with("Raw Input") && e.kind == "move" && e.extra == x).collect();
                                let hook_ok = hook.len() == 2 && hook.iter().all(|e| e.injected);
                                let raw_ok = raw.len() == 2 && raw.iter().all(|e| e.device == 0);
                                ok &= hook_ok && raw_ok;
                                lines.push(format!("{name} ({x:#x}): mouse hook saw {} moves, marked as sent by a program: {}; Raw Input saw {}, all with no device: {}; Raw Input classes them as {:?}",
                                    hook.len(), hook.iter().all(|e| e.injected), raw.len(), raw.iter().all(|e| e.device == 0), gate::classify_raw(false, x as u32, gate::MOVE)));
                            }
                            add!("mouse_own_events_distinguishable", Some(ok), format!("{}. The person's pointer reaches Raw Input with no device too (manual runs), so in Raw Input only the tag tells EsyPilot's moves apart; the hook adds whether Windows marked a move as sent by a program", lines.join("; ")));
                        }
                        // Another program's mouse hook, called before EsyPilot's, swallows the person's pointer moves while
                        // EsyPilot types (owner's mouse investigation). A helper (--swallow-marked) stands in for that
                        // program and swallows marked moves only, so the heartbeat still passes. Raw Input still sees the
                        // moves and must stop the typing (D-034).
                        {
                            use crate::keyhook::gate;
                            let ready = scratch.join("swallow-typing-ready.txt");
                            let (mut good, mut lines) = (0, Vec::new());
                            for k in 1..=3 {
                                clear(&a_notes);
                                let _ = std::fs::remove_file(&ready);
                                let r2 = ready.clone();
                                let h = when_typing(a_notes.clone(), Box::new(move || {
                                    let child = std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--swallow-marked", "3"]).arg(&r2).spawn();
                                    let Ok(mut child) = child else { return false };
                                    let end = Instant::now() + std::time::Duration::from_secs(3);
                                    while !r2.exists() && Instant::now() < end {
                                        std::thread::sleep(std::time::Duration::from_millis(10));
                                    }
                                    let installed = r2.exists();
                                    let before = gate::marked_counts();
                                    if installed {
                                        for _ in 0..5 {
                                            gate::send_mouse(gate::MARK);
                                            std::thread::sleep(std::time::Duration::from_millis(100));
                                        }
                                    }
                                    let after = gate::marked_counts();
                                    *SWALLOWED.lock().unwrap() = [after[1] - before[1], after[3] - before[3]];
                                    let end = Instant::now() + std::time::Duration::from_secs(10);
                                    while !matches!(child.try_wait(), Ok(Some(_))) && Instant::now() < end {
                                        std::thread::sleep(std::time::Duration::from_millis(50));
                                    }
                                    if let Ok(None) = child.try_wait() {
                                        let _ = child.kill(); // only the helper this check started
                                    }
                                    installed
                                }));
                                let (r, c) = input::type_text_with(&permits, &a_notes, &digits, false, std::time::Duration::from_millis(4), None);
                                let installed = h.join().unwrap_or(false);
                                let [hook, raw] = *SWALLOWED.lock().unwrap();
                                let run = last_run();
                                let field = read(&a_notes);
                                let exact = field == digits[..(c.passed as usize).min(digits.len())];
                                let after = run.as_ref().map(|x| x.typed_after_stop);
                                let ok = installed && hook == 0 && raw == 10 && exact && after.is_some_and(|n| n <= 1) && (c.passed as usize) < digits.len()
                                    && matches!(r, Err(ToolError::PersonActed(ref m)) if m.contains("the mouse moved"));
                                good += ok as u32;
                                lines.push(format!("trial {k}: helper's hooks installed {installed}; of 10 marked moves EsyPilot's mouse hook saw {hook}, Raw Input {raw}; {} of {} characters typed, {after:?} after the stop, field exact {exact}; result {}",
                                    c.passed, digits.len(), match &r { Ok(_) => "typed to the end".to_string(), Err(e) => format!("{e:?}") }));
                            }
                            add!("mouse_moves_swallowed_by_another_hook_stop_typing", Some(good == 3), format!("{good} of 3 trials; {}", lines.join("; ")));
                        }
                        let before = tools::act(&permits, &sel(&sa, "status"), tools::Action::Read, None).map(|d| d.observed).unwrap_or_default();
                        // The pointer is the person's (D-035): without their OK a click is refused and nothing is touched.
                        let pointer = || {
                            let mut p = ::windows::Win32::Foundation::POINT::default();
                            unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.map(|_| (p.x, p.y)).ok()
                        };
                        let p0 = pointer();
                        let refused = input::click(&permits, &sel(&sa, "apply"), None);
                        let p1 = pointer();
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let still = tools::act(&permits, &sel(&sa, "status"), tools::Action::Read, None).map(|d| d.observed).unwrap_or_default();
                        add!("mouse_click_refused_without_the_persons_ok", Some(matches!(refused, Err(ToolError::Denied(ref m)) if m.contains("mouse pointer")) && p0.is_some() && p0 == p1 && still == before),
                            format!("{refused:?}; pointer {p0:?} then {p1:?}; status {before:?} then {still:?}"));
                        let lent = permits::Permits { pointer: true, ..permits.clone() };
                        let c = input::click(&lent, &sel(&sa, "apply"), None);
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let after = tools::act(&permits, &sel(&sa, "status"), tools::Action::Read, None).map(|d| d.observed).unwrap_or_default();
                        add!("mouse_click_and_pointer_returns", Some(c.as_ref().is_ok_and(|(_, back)| *back) && after != before && after.starts_with("Applied")),
                            format!("{c:?}; status {before:?} then {after:?}"));
                        // A hand that is still moving, as it is just after a yes: EsyPilot waits for it, but not for ever.
                        let hand = |ms: u64| {
                            a.command("status Waiting");
                            std::thread::sleep(std::time::Duration::from_millis(400));
                            let moving = std::thread::spawn(move || {
                                let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
                                while std::time::Instant::now() < end {
                                    crate::keyhook::gate::send_mouse(0);
                                    std::thread::sleep(std::time::Duration::from_millis(20));
                                }
                                std::time::Instant::now()
                            });
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            let r = input::click(&lent, &sel(&sa, "apply"), None);
                            let done = std::time::Instant::now();
                            let still = moving.join().map(|t| done.saturating_duration_since(t).as_millis()).unwrap_or(0);
                            std::thread::sleep(std::time::Duration::from_millis(300));
                            (r, still, tools::act(&permits, &sel(&sa, "status"), tools::Action::Read, None).map(|d| d.observed).unwrap_or_default())
                        };
                        let (soon, never) = (hand(1500), hand(5000));
                        add!("mouse_click_waits_for_a_still_hand", Some(soon.0.is_ok() && soon.1 > 0 && soon.2.starts_with("Applied") && matches!(never.0, Err(ToolError::PersonActed(_))) && never.2 == "Waiting"),
                            format!("moving for 1.5 s: {:?}, clicked and back {} ms after it stopped, status {:?}; moving for 5 s: {:?}, status {:?}", soon.0, soon.1, soon.2, never.0, never.2));
                        let enter_click = input::click(&lent, &sel(&sa, "risk_delete"), None);
                        add!("mouse_refuses_consequential", Some(matches!(enter_click, Err(ToolError::Denied(_)))), format!("{enter_click:?}"));
                    }
                    (x, y) => add!("keys_type_unicode_reads_back", Some(false), format!("{:?} {:?}", x.err(), y.err())),
                }
                a.close();
                b.close();
            }
            (a, b) => add!("keys_type_unicode_reads_back", Some(false), format!("{:?} {:?}", a.err(), b.err())),
        }
        add!("diag_person_input_during_test", None, format!("key presses and clicks by the person while the keyboard tests ran: {}", crate::keyhook::PERSON.load(Ordering::Relaxed) - person_before));

        // Step 8: OCR of the test's own window, and the file tools inside the test's own granted folder.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let wr = crate::selftest::window_rect(fx.hwnd);
                match ocr::read_window(fx.hwnd.0 as isize) {
                    Ok(r) => {
                        let _ = std::fs::write(scratch.join("fixture-ocr.json"), serde_json::to_string_pretty(&r).unwrap_or_default()); // the test's own window only
                        let text = r.text().to_lowercase();
                        let inside = r.lines.iter().all(|l| l.rect[0] >= wr.left && l.rect[1] >= wr.top && l.rect[2] <= wr.right && l.rect[3] <= wr.bottom);
                        let want = ["cannot be changed", "apply", "unavailable", "ready"];
                        let missing: Vec<_> = want.iter().filter(|w| !text.contains(*w)).collect();
                        add!("ocr_reads_known_text", Some(missing.is_empty() && inside && !text.contains("fixture-secret")),
                            format!("{} lines in {} ms ({}); missing {missing:?}; every line inside the window: {inside}", r.lines.len(), r.ms, r.language));
                    }
                    Err(e) => add!("ocr_reads_known_text", Some(false), format!("{e:?}")),
                }
                fx.close();
            }
            Err(e) => add!("ocr_reads_known_text", Some(false), e),
        }
        let gone = ocr::read_window(0);
        add!("ocr_refuses_closed_window", Some(matches!(gone, Err(ToolError::Stale(_)))), format!("{gone:?}"));

        let root = scratch.join("files");
        let made = [root.join("Q3 report.txt"), root.join("2026").join("December").join("report final.docx"), root.join("notes.txt"), root.join("2026").join("budget.xlsx")]
            .iter().all(|p| p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(p, "EsyPilot automation test").is_ok());
        let t = Instant::now();
        let found = files::search(&permits, &root, "report", &[], 50);
        let names: Vec<String> = found.as_ref().map(|s| { let mut v: Vec<_> = s.found.iter().map(|f| f.path.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect(); v.sort(); v }).unwrap_or_default();
        add!("files_search_in_granted_folder", Some(made && names == ["Q3 report.txt", "report final.docx"] && found.as_ref().is_ok_and(|s| s.complete)),
            format!("found {names:?} in {} ms, {} entries looked at", t.elapsed().as_millis(), found.as_ref().map_or(0, |s| s.visited)));
        let windir = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
        let outside = files::search(&permits, &windir, "notepad", &[], 5);
        let script = root.join("run.cmd");
        let _ = std::fs::write(&script, "echo EsyPilot test");
        let open_script = files::may_open(&permits, &script);
        let open_outside = files::may_open(&permits, &windir.join("win.ini"));
        let open_missing = files::may_open(&permits, &root.join("missing.txt"));
        let open_ok = files::may_open(&permits, &root.join("notes.txt"));
        add!("files_refuse_outside_and_programs", Some(matches!(outside, Err(ToolError::Denied(_))) && matches!(open_script, Err(ToolError::Denied(_)))
            && matches!(open_outside, Err(ToolError::Denied(_))) && matches!(open_missing, Err(ToolError::NotFound(_))) && open_ok.is_ok()),
            format!("search outside: {:?}; open .cmd: {open_script:?}; open outside: {open_outside:?}; missing: {open_missing:?}; a granted .txt: {open_ok:?}", outside.err()));
        match files::recent(&permits) {
            // Names of the person's recent files are never written here: counts only.
            Ok((total, mine)) => add!("files_recent_items_listed", Some(true), format!("{total} Recent items read; {} inside granted folders (the test grants only its own folder)", mine.len())),
            Err(e) => add!("files_recent_items_listed", Some(false), format!("{e:?}")),
        }

        // The developer inspector (D-030, D-031), run as its own process like a developer would, on the test's own window.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let file = scratch.join("inspect-fixture.json");
                let exe = std::env::current_exe().unwrap_or_default();
                let t = Instant::now();
                let code = std::process::Command::new(&exe).arg("--inspect").arg(fx.pid.to_string()).arg(&file).arg("2").status().ok().and_then(|s| s.code());
                let ms = t.elapsed().as_millis();
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                let nodes = v["snapshot"]["nodes"].as_array().cloned().unwrap_or_default();
                let node = |aid: &str| nodes.iter().find(|n| n["automation_id"] == aid).cloned().unwrap_or_default();
                let leaks: Vec<&str> = ["cannot be changed", "fixture-secret", "esypilot-fixture", "Yellow"].into_iter().filter(|t| text.contains(t)).collect();
                let ok = code == Some(0) && v["redacted"] == true && node("apply")["name"] == "Apply" && node("fixed")["value"] == "[text, 27 chars]"
                    && nodes.first().is_some_and(|n| n["name"].as_str().is_some_and(|t| t.starts_with("[text,"))) && leaks.is_empty();
                add!("inspector_redacts_content", Some(ok), format!("exit {code:?} in {ms} ms, {} nodes; Apply button named {}; read-only box {}; title {}; content found in the file: {leaks:?}",
                    nodes.len(), node("apply")["name"], node("fixed")["value"], nodes.first().map(|n| n["name"].clone()).unwrap_or_default()));
                let none = scratch.join("inspect-none.json");
                let code = std::process::Command::new(&exe).args(["--inspect", "NoSuch.App_0000!App"]).arg(&none).status().ok().and_then(|s| s.code());
                let err = std::fs::read_to_string(&none).unwrap_or_default();
                add!("inspector_unknown_target", Some(code == Some(1) && err.contains("NotFound")), format!("exit {code:?}: {}", err.split_whitespace().collect::<Vec<_>>().join(" ")));
                fx.close();
            }
            Err(e) => add!("inspector_redacts_content", Some(false), e),
        }

        // Step 9 (owner's OK, 20 December 2026): real apps, read only. The test opens its own File Explorer window on its
        // own folder and its own Excel instance on its own file, snapshots them and closes only what it opened.
        if std::env::args().any(|a| a == "--real-apps") {
            real_apps(&scratch, &mut checks);
        } else {
            add!("real_apps", None, "not requested (add --real-apps / measure.ps1 -RealApps)".to_string());
        }

        let db = app.state::<crate::Shared>().db.clone();
        checks.extend(crate::agent::tools_test(&db, &scratch)); // Milestone 4, step 3
        // Milestone 4, step 9: the agent cursor was at every control before anything was done to it.
        let went = crate::ARRIVALS.lock().unwrap().take().unwrap_or_default();
        let missed: Vec<_> = went.iter().filter(|w| !w.1).collect();
        let kinds: std::collections::BTreeSet<_> = went.iter().map(|w| w.0.split(['(', ' ']).next().unwrap_or_default()).collect();
        checks.push(Check { name: "cursor_arrives_before_each_action", pass: Some(went.len() > 20 && missed.is_empty()),
            detail: format!("{} actions of {kinds:?}; not there: {missed:?}; longest wait {} ms", went.len(), went.iter().map(|w| w.2).max().unwrap_or(0)) });
        match (app.state::<crate::Shared>().cursor.clone(), Fixture::start(&scratch)) {
            (Some(c), Ok(fx)) => {
                checks.extend(crate::agent::on_the_way_test(&db, &fx, &c));
                fx.close();
            }
            (c, fx) => checks.push(Check { name: "agent_stopped_before_the_cursor_arrives", pass: Some(false), detail: format!("cursor {}, window {:?}", c.is_some(), fx.err()) }),
        }
        diagnostic_witnesses(&scratch, &mut checks);
        data_isolation(&scratch, &mut checks);
        // Milestone 4, step 1 (D-050): after a key press in another program's window Windows refuses to bring a window
        // forward, and then nothing may be typed or moved. A helper program presses Shift in the test window in front.
        // Last, because Windows goes on refusing afterwards.
        match (Fixture::start(&scratch), Fixture::start(&scratch)) {
            (Ok(a), Ok(b)) => {
                let sent = std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--send-input", "key", &(input::front().0 as isize).to_string()]).status();
                std::thread::sleep(std::time::Duration::from_millis(500));
                let c = super::front::refused_types_nothing(&permits, [a.hwnd, b.hwnd]);
                checks.push(Check { name: c.name, pass: c.pass, detail: format!("helper's Shift: {:?}; {}", sent.map(|s| s.code()), c.detail) });
                checks.push(crate::agent::behind_test(&db, [&a, &b]));
                a.close();
                b.close();
            }
            (a, b) => checks.push(Check { name: "front_refused_types_nothing", pass: Some(false), detail: format!("{:?} {:?}", a.err(), b.err()) }),
        }

        finish(&app, &out, checks, Vec::new());
    });
}

/// `esypilot.exe --interrupt-test <out.json>` (Milestone 2 review): the manual check that the person's own key press,
/// click and mouse movement stop EsyPilot. Run by the person through `scripts/interrupt-test.ps1`, which gives it its own
/// data folder. Two calibration steps first record what the hooks see of the person with nothing being typed: with
/// EsyPilot's own message box in front (decision D-027), then with the test window in front. Then three tests, each with
/// up to three attempts; every attempt is recorded. Nothing is typed anywhere but the test window. Writes results, quits.
/// The input diagnostic (owner, 21 December 2026) adds, without changing the tests or their criteria: the devices
/// Windows reports, the touchpad setting, an automatic hook-order check, five watching
/// stages with nothing typed (heartbeat off, on, and in parts; the external mouse), and for every calibration, stage
/// and attempt a timeline from the hooks, Raw Input, Windows' key state and the test window itself, written to
/// `diagnostic.json` beside the results.
pub fn interrupt(app: AppHandle, out: PathBuf) {
    use crate::keyhook::gate;
    std::thread::spawn(move || {
        let _ = unsafe { ::windows::Win32::System::Com::CoInitializeEx(None, ::windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let scratch = out.parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let mut checks = Vec::new();
        let permits = {
            let st = app.state::<crate::Shared>();
            let db = st.db.lock().unwrap();
            let _ = permits::grant_app(&db, "powershell.exe", "", ""); // the fixture, in this test's own data folder
            permits::Permits::load(&db, "")
        };
        let ask = |text: &str| {
            use ::windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDOK, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST};
            let (t, c): (Vec<u16>, Vec<u16>) = (text.encode_utf16().chain([0]).collect(), "EsyPilot interruption test".encode_utf16().chain([0]).collect());
            (unsafe { MessageBoxW(None, ::windows::core::PCWSTR(t.as_ptr()), ::windows::core::PCWSTR(c.as_ptr()), MB_OKCANCEL | MB_TOPMOST | MB_SETFOREGROUND) }) == IDOK
        };
        let digits: String = "0123456789".repeat(200);
        let witness = scratch.join("test-window-input.csv");
        let mut diag: Vec<serde_json::Value> = Vec::new();
        let mut record = |name: &str, evs: Vec<gate::Ev>| -> String {
            let s = super::diagnose::summary(&evs);
            diag.push(serde_json::json!({ "name": name, "summary": s, "events": evs }));
            s
        };
        let mut about = serde_json::json!({});
        match Fixture::start_with(&scratch, Some(&witness)) {
            Ok(fx) => {
                let h = fx.hwnd.0 as isize;
                match uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h)) {
                    Ok(s) => {
                        let notes = s.by_automation_id("notes").map(|(_, x)| x.clone()).expect("fixture notes field");
                        // What could change how Windows delivers input: EsyPilot's own privilege level, the test window's, and power.
                        let own = super::windows::process_info(std::process::id()).1;
                        let fixture = super::windows::process_info(super::windows::pid_of(fx.hwnd)).1;
                        let mut power = ::windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
                        let _ = unsafe { ::windows::Win32::System::Power::GetSystemPowerStatus(&mut power) };
                        checks.push(Check { name: "environment", pass: None, detail: format!("EsyPilot elevated {own}; test window elevated {fixture}; on mains power {}; Raw Input watch registered {}",
                            match power.ACLineStatus { 1 => "yes", 0 => "no", _ => "unknown" }, crate::keyhook::gate::raw_ready()) });
                        // The input diagnostic: what Windows reports, what else is running, and the hook-order check.
                        let devices = gate::devices();
                        let reg = gate::raw_registered();
                        checks.push(Check { name: "input_devices", pass: None, detail: format!("Raw Input delivered to EsyPilot: keyboard {}, mouse {}; devices: {}", reg.0, reg.1,
                            devices.iter().map(|d| format!("{} {} ({:#x})", d.kind, d.name, d.handle)).collect::<Vec<_>>().join("; ")) });
                        let touchpad = super::diagnose::touchpad_settings();
                        checks.push(Check { name: "touchpad_settings", pass: None, detail: touchpad.clone() });
                        apps::focus_window(fx.hwnd); // keys reach no keyboard hook while an EsyPilot window is in front (D-027)
                        let order = super::diagnose::hook_order_check(&scratch);
                        checks.push(Check { name: "hook_order_check", pass: None, detail: order.clone() });
                        about = serde_json::json!({ "devices": devices, "raw_input_registered": [reg.0, reg.1], "touchpad": touchpad, "hook_order_check": order });
                        // Calibration 1: EsyPilot's own window in front.
                        let before = gate::seen();
                        let watch = super::diagnose::Watch::start(Some(&witness));
                        let go = ask("Calibration 1 of 2: nothing is typed.\n\nWhile this box is open, press the Shift key once. Then click OK with the mouse.");
                        let c1 = gate::seen().since(&before);
                        let t = record("calibration_with_esypilot_box_in_front", watch.finish());
                        checks.push(Check { name: "calibration_with_esypilot_box_in_front", pass: None, detail: if go { format!("{}; watchers answering a heartbeat afterwards: {}; timeline: {t}", c1.describe(), super::diagnose::alive()) } else { "cancelled".into() } });
                        // Calibration 2: the test window in front, nothing typed.
                        if ask("Calibration 2 of 2: nothing is typed.\n\nWhen you press OK, the test window comes to the front for 8 seconds. In that time press Shift once, then click once on its grey area.") {
                            apps::focus_window(fx.hwnd);
                            let before = gate::seen();
                            let watch = super::diagnose::Watch::start(Some(&witness));
                            std::thread::sleep(std::time::Duration::from_secs(8));
                            let fi = super::windows::info(super::windows::hwnd(unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize));
                            let t = record("calibration_with_test_window_in_front", watch.finish());
                            checks.push(Check { name: "calibration_with_test_window_in_front", pass: None, detail: format!("{}; ms since each hook was last called (keyboard, mouse): {:?}; watchers answering a heartbeat afterwards: {}; in front at the end: {} (elevated {}); timeline: {t}",
                                gate::seen().since(&before).describe(), gate::since_last_call_ms(), super::diagnose::alive(), std::path::Path::new(&fi.image).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), fi.elevated) });
                        } else {
                            checks.push(Check { name: "calibration_with_test_window_in_front", pass: None, detail: "cancelled".into() });
                        }
                        // Watching stages: nothing is typed; the heartbeat is off, on, or in parts, so its effect on the
                        // person's input can be seen. Diagnostic only: none of them is a pass or a fail.
                        let stages: [(&'static str, Option<(bool, bool)>, &str); 5] = [
                            ("watch_heartbeat_off", None, "the heartbeat is off"),
                            ("watch_heartbeat_on", Some((true, true)), "the heartbeat runs as it does while typing"),
                            ("watch_heartbeat_without_key_release", Some((false, true)), "the heartbeat runs without its key release"),
                            ("watch_heartbeat_without_pointer_move", Some((true, false)), "the heartbeat runs without its pointer move"),
                            ("watch_heartbeat_on_external_mouse", Some((true, true)), "the heartbeat runs as it does while typing.\n\nUse your external mouse for this stage, not the touchpad. If no external mouse is connected, press Cancel to skip it"),
                        ];
                        for (k, (name, beat, what)) in stages.iter().enumerate() {
                            if !ask(&format!("Watching stage {} of 5: nothing is typed, and {what}.\n\nPress Enter to start (do not click OK). The test window comes to the front for 10 seconds. In that time:\n1. move the pointer a little over the test window\n2. click once on its grey area\n3. wait a moment, then press Shift once", k + 1)) {
                                checks.push(Check { name, pass: None, detail: "cancelled".into() });
                                continue;
                            }
                            apps::focus_window(fx.hwnd);
                            let watch = super::diagnose::Watch::start(Some(&witness));
                            let t = Instant::now();
                            let mut sent = (0u32, 0u32);
                            let mut shown = u64::MAX;
                            while t.elapsed() < std::time::Duration::from_secs(10) {
                                let left = 10 - t.elapsed().as_secs();
                                if left != shown {
                                    shown = left;
                                    fx.command(&format!("status Watching: move, click, then Shift. {left} s left"));
                                }
                                if let Some((key, mouse)) = beat {
                                    sent.0 += 1;
                                    sent.1 += gate::send_probe(*key, *mouse) as u32;
                                }
                                std::thread::sleep(gate::HEARTBEAT);
                            }
                            fx.command("status Ready");
                            let t = record(name, watch.finish());
                            checks.push(Check { name, pass: None, detail: format!("heartbeats sent {} (taken by Windows {}); ms since each hook was last called (keyboard, mouse): {:?}; watchers answering a heartbeat afterwards: {}; {t}",
                                sent.0, sent.1, gate::since_last_call_ms(), super::diagnose::alive()) });
                        }
                        let tests = [
                            ("manual_key_stops_typing", gate::PERSON_KEY, "Press Enter to start (do not click OK), then take your hands off the mouse.\n\nWhen numbers appear in the test window, press Shift once."),
                            ("manual_click_stops_typing", gate::PERSON_CLICK, "First rest the mouse pointer on the grey part of the test window, without clicking. Then press Enter to start (do not click OK).\n\nKeep the mouse still. When numbers appear, click once without moving it."),
                            ("manual_move_stops_typing", gate::PERSON_MOVE, "Press Enter to start (do not click OK).\n\nWhen numbers appear, move the mouse a little."),
                        ];
                        for (n, (name, want, how)) in tests.iter().enumerate() {
                            let mut attempts = Vec::new();
                            let mut passed = None;
                            for attempt in 1..=3 {
                                let _ = tools::act(&permits, &notes, tools::Action::SetText(String::new()), None);
                                let again = if attempt > 1 { format!("Attempt {attempt} of 3. The last attempt: {}\n\n", attempts.last().map(String::as_str).unwrap_or("")) } else { String::new() };
                                if !ask(&format!("Test {} of 3. {again}EsyPilot will type numbers into its own test window for up to 30 seconds.\n\n{how}\n\nTyping should stop at once.", n + 1)) {
                                    attempts.push("cancelled".into());
                                    break;
                                }
                                let t = Instant::now();
                                let watch = super::diagnose::Watch::start(Some(&witness));
                                let (r, c) = input::type_text_with(&permits, &notes, &digits, false, std::time::Duration::from_millis(60), None);
                                let secs = t.elapsed().as_secs_f32();
                                let timeline = record(&format!("{name}_attempt_{attempt}"), watch.finish());
                                let run = input::LAST_RUN.lock().map(|x| x.clone()).unwrap_or(None);
                                let field = tools::act(&permits, &notes, tools::Action::Read, None).map(|d| d.observed).unwrap_or_default();
                                let exact = field == digits[..(c.passed as usize).min(digits.len())];
                                let why = run.as_ref().map(|x| x.stop).unwrap_or(0);
                                let right = why & !gate::FROM_PROGRAM == *want; // the person's device may reach Windows through a program (recorded)
                                let after = run.as_ref().map(|x| x.typed_after_stop).unwrap_or(u64::MAX);
                                let ok = right && exact && after <= 1 && (c.passed as usize) < digits.len() && matches!(r, Err(ToolError::PersonActed(_)));
                                let outcome = match &r { Ok(_) => "typed to the end".to_string(), Err(e) => format!("{e:?}") };
                                attempts.push(format!("stopped by: {}; after {secs:.1} s with {} of {} characters typed, {after} after the stop; the field holds exactly those: {exact}; typing noticed it {:.1} ms after it; in front: {}; {}; result: {outcome}; timeline: {timeline}",
                                    gate::person_words(why).unwrap_or("not by the person"), c.passed, digits.len(), run.as_ref().and_then(|x| x.reaction_us).unwrap_or(0) as f64 / 1000.0,
                                    run.as_ref().map(|x| x.front.as_str()).unwrap_or("unknown"), run.as_ref().map(|x| x.seen.describe()).unwrap_or_default()));
                                if ok {
                                    passed = Some(attempt);
                                    break;
                                }
                            }
                            checks.push(Check { name, pass: if attempts.last().is_some_and(|a| a == "cancelled") && passed.is_none() { None } else { Some(passed.is_some()) },
                                detail: format!("{} of {} attempts; {}", passed.map_or("failed all".to_string(), |a| format!("passed on attempt {a}")), attempts.len(),
                                    attempts.iter().enumerate().map(|(k, a)| format!("attempt {}: {a}", k + 1)).collect::<Vec<_>>().join(" | ")) });
                        }
                    }
                    Err(e) => checks.push(Check { name: "manual_key_stops_typing", pass: Some(false), detail: format!("the test window could not be read: {e:?}") }),
                }
                fx.close();
            }
            Err(e) => checks.push(Check { name: "manual_key_stops_typing", pass: Some(false), detail: e }),
        }
        about["windows"] = serde_json::Value::Array(diag);
        about["note"] = "Times in ms from the start of each window. Keys only as Shift, Enter, Esc, Ctrl, Alt, Win or other. Watchers: keyboard hook, mouse hook, Raw Input (with or without a device); witnesses: key state (Windows' Shift and button state), pointer position, test window (the input it received itself)".into();
        let _ = std::fs::write(out.with_file_name("diagnostic.json"), serde_json::to_string_pretty(&about).unwrap_or_default());
        let summary: Vec<String> = checks.iter().filter(|c| c.pass.is_some()).map(|c| format!("{}: {}", c.name, if c.pass == Some(true) { "passed" } else { "FAILED" })).collect();
        {
            use ::windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK, MB_TOPMOST};
            let t: Vec<u16> = format!("Done. Thank you.\n\n{}", summary.join("\n")).encode_utf16().chain([0]).collect();
            let c: Vec<u16> = "EsyPilot interruption test".encode_utf16().chain([0]).collect();
            unsafe { MessageBoxW(None, ::windows::core::PCWSTR(t.as_ptr()), ::windows::core::PCWSTR(c.as_ptr()), MB_OK | MB_TOPMOST) };
        }
        finish(&app, &out, checks, Vec::new());
    });
}

/// `esypilot.exe --mouse-check <out.json>` (owner's mouse investigation, 21 December 2026): records, with nothing typed,
/// what EsyPilot's mouse hook and Raw Input see of the person's touchpad and external mouse, against Windows' own button
/// state and pointer position and the test window's own record. Two rounds per device, 15 seconds each, with the
/// heartbeat running as it does while typing. Diagnostic only: nothing passes or fails, and nothing here changes when
/// automation stops. Run by the person through `scripts/mouse-check.ps1`, which gives it its own data folder.
pub fn mouse_check(app: AppHandle, out: PathBuf) {
    use crate::keyhook::gate;
    use super::diagnose::{mouse_agreement, MouseTally, Watch};
    std::thread::spawn(move || {
        let _ = unsafe { ::windows::Win32::System::Com::CoInitializeEx(None, ::windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let scratch = out.parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let title: Vec<u16> = "EsyPilot mouse check".encode_utf16().chain([0]).collect();
        let ask = |text: &str| {
            use ::windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDOK, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST};
            let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
            (unsafe { MessageBoxW(None, ::windows::core::PCWSTR(t.as_ptr()), ::windows::core::PCWSTR(title.as_ptr()), MB_OKCANCEL | MB_TOPMOST | MB_SETFOREGROUND) }) == IDOK
        };
        let mut checks = Vec::new();
        let devices = gate::devices();
        checks.push(Check { name: "input_devices", pass: None, detail: format!("Raw Input delivered to EsyPilot (keyboard, mouse): {:?}; devices: {}", gate::raw_registered(),
            devices.iter().map(|d| format!("{} {} ({:#x})", d.kind, d.name, d.handle)).collect::<Vec<_>>().join("; ")) });
        checks.push(Check { name: "touchpad_settings", pass: None, detail: super::diagnose::touchpad_settings() });
        let witness = scratch.join("test-window-input.csv");
        let mut diag: Vec<serde_json::Value> = Vec::new();
        let mut totals = [MouseTally::default(), MouseTally::default()];
        match Fixture::start_with(&scratch, Some(&witness)) {
            Ok(fx) => {
                let stages: [(&'static str, usize, u32, &str); 4] = [
                    ("round_1_touchpad", 0, 1, "the touchpad only"),
                    ("round_1_external_mouse", 1, 1, "the external mouse only"),
                    ("round_2_touchpad", 0, 2, "the touchpad only"),
                    ("round_2_external_mouse", 1, 2, "the external mouse only"),
                ];
                for (name, which, round, how) in stages {
                    let skip = if which == 1 { "\n\nIf no external mouse is connected, press Cancel to skip this stage." } else { "" };
                    if !ask(&format!("Round {round} of 2, using {how}.\n\nPress Enter to start (do not click OK). The test window comes to the front for 15 seconds. In that time, using {how}:\n1. move the pointer around over the test window for a few seconds\n2. then click 10 times on its grey area\n\nNothing is typed.{skip}")) {
                        checks.push(Check { name, pass: None, detail: "cancelled".into() });
                        continue;
                    }
                    apps::focus_window(fx.hwnd);
                    let watch = Watch::start(Some(&witness));
                    let t = Instant::now();
                    let (mut sent, mut shown) = (0u32, u64::MAX);
                    while t.elapsed() < std::time::Duration::from_secs(15) {
                        let left = 15 - t.elapsed().as_secs();
                        if left != shown {
                            shown = left;
                            fx.command(&format!("status Mouse check: move, then click 10 times. {left} s left"));
                        }
                        sent += gate::send_probe(true, true) as u32; // the heartbeat, as while typing
                        std::thread::sleep(gate::HEARTBEAT);
                    }
                    fx.command("status Ready");
                    let evs = watch.finish();
                    let (s, tally) = mouse_agreement(&evs, &devices);
                    totals[which].add(&tally);
                    diag.push(serde_json::json!({ "name": name, "summary": s, "tally": tally, "events": evs }));
                    checks.push(Check { name, pass: None, detail: format!("heartbeats taken by Windows {sent}; watchers answering a heartbeat afterwards: {}; {s}", super::diagnose::alive()) });
                }
                fx.close();
            }
            Err(e) => checks.push(Check { name: "round_1_touchpad", pass: Some(false), detail: format!("the test window did not start: {e}") }),
        }
        checks.push(Check { name: "touchpad_both_rounds", pass: None, detail: totals[0].describe() });
        checks.push(Check { name: "external_mouse_both_rounds", pass: None, detail: totals[1].describe() });
        let about = serde_json::json!({ "devices": devices, "touchpad_both_rounds": totals[0], "external_mouse_both_rounds": totals[1], "windows": diag,
            "note": "Times in ms from the start of each stage. Watchers: mouse hook, Raw Input (with or without a device); witnesses: key state (Windows' button state), pointer position, test window. extra: the event's extra information; delta: Raw Input's reported movement" });
        let _ = std::fs::write(out.with_file_name("diagnostic.json"), serde_json::to_string_pretty(&about).unwrap_or_default());
        {
            use ::windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK, MB_TOPMOST};
            let missed = |t: &MouseTally| format!("{} of {} presses and {} of {} pointer changes missed by the mouse hook", t.presses_missed, t.presses, t.pointer_changes_missed, t.pointer_changes);
            let t: Vec<u16> = format!("Done. Thank you.\n\nTouchpad: {}\nExternal mouse: {}", missed(&totals[0]), missed(&totals[1])).encode_utf16().chain([0]).collect();
            unsafe { MessageBoxW(None, ::windows::core::PCWSTR(t.as_ptr()), ::windows::core::PCWSTR(title.as_ptr()), MB_OK | MB_TOPMOST) };
        }
        finish(&app, &out, checks, Vec::new());
    });
}

/// `esypilot.exe --send-input <key|click> <window>`: the automation test's helper, a separate program standing in for
/// the person or another app. It sends Shift (key) or a left click where the pointer is (click), without EsyPilot's
/// tag, and only if `window` is in front (key) or under the pointer (click). Exit: 0 sent, 1 bad arguments, 2 the
/// window was not there, 3 Windows refused the input.
pub fn send_input(args: &[String]) -> i32 {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::*;
    use ::windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetCursorPos, GetForegroundWindow, WindowFromPoint, GA_ROOT};
    let (Some(kind), Some(w)) = (args.first(), args.get(1).and_then(|a| a.parse::<isize>().ok())) else { return 1 };
    let root = |h: ::windows::Win32::Foundation::HWND| unsafe { GetAncestor(h, GA_ROOT) }.0 as isize;
    let inputs: Vec<INPUT> = match kind.as_str() {
        "key" => {
            if root(unsafe { GetForegroundWindow() }) != w {
                return 2;
            }
            [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP].map(|f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_SHIFT, dwFlags: f, ..Default::default() } } }).to_vec()
        }
        "click" => {
            let mut p = ::windows::Win32::Foundation::POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_err() || root(unsafe { WindowFromPoint(p) }) != w {
                return 2;
            }
            [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } }).to_vec()
        }
        _ => return 1,
    };
    if unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } as usize != inputs.len() {
        return 3;
    }
    0
}

/// The input diagnostic's own proof (owner, 21 December 2026): with the test window in front, a separate program sends
/// Shift and then a click on it, and every watcher and witness the manual test relies on must see both: the hooks, Raw
/// Input (no device: a program sent them), Windows' key state and the test window itself. Also runs the hook-order
/// check, which is recorded, not judged.
fn diagnostic_witnesses(scratch: &std::path::Path, checks: &mut Vec<Check>) {
    use crate::keyhook::gate::Ev;
    let witness = scratch.join("witness-check.csv");
    let fx = match Fixture::start_with(scratch, Some(&witness)) {
        Ok(f) => f,
        Err(e) => return checks.push(Check { name: "diagnostic_witnesses_see_input", pass: Some(false), detail: e }),
    };
    let h = fx.hwnd.0 as isize;
    let status = uia::call(std::time::Duration::from_secs(5), move |u| snapshot::take(u, h)).ok().and_then(|s| s.by_automation_id("status").map(|(n, _)| n.rect));
    let mut was = ::windows::Win32::Foundation::POINT::default();
    let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut was) };
    apps::focus_window(fx.hwnd);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let watch = super::diagnose::Watch::start(Some(&witness));
    let helper = |kind: &str| std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--send-input", kind, &h.to_string()]).status().ok().and_then(|s| s.code());
    let key = helper("key");
    if let Some(r) = status {
        let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::SetCursorPos(r[0] + 40, (r[1] + r[3]) / 2) };
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    let click = helper("click");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let evs = watch.finish();
    // With the test window in front: while an EsyPilot window is, keys reach no program's keyboard hook (D-027).
    apps::focus_window(fx.hwnd);
    let order = super::diagnose::hook_order_check(scratch);
    let _ = unsafe { ::windows::Win32::UI::WindowsAndMessaging::SetCursorPos(was.x, was.y) };
    fx.close();
    let saw = |by: &str, kind: &str| evs.iter().any(|e: &Ev| e.by == by && e.kind == kind && e.down == Some(true) && (kind != "key" || e.key == "Shift"));
    let need = [("keyboard hook", "key"), ("Raw Input, no device", "key"), ("key state", "key"), ("test window", "key"),
        ("mouse hook", "click"), ("Raw Input, no device", "click"), ("key state", "click"), ("test window", "click")];
    let missing: Vec<String> = need.iter().filter(|(b, k)| !saw(b, k)).map(|(b, k)| format!("{b} ({k})")).collect();
    checks.push(Check { name: "diagnostic_witnesses_see_input", pass: Some(key == Some(0) && click == Some(0) && missing.is_empty()),
        detail: format!("helper exit codes: key {key:?}, click {click:?}; missed by: {missing:?}; {}", super::diagnose::summary(&evs)) });
    checks.push(Check { name: "hook_order_check", pass: None, detail: order });
    let devices = crate::keyhook::gate::devices();
    let has = |k: &str| devices.iter().any(|d| d.kind == k && !d.name.is_empty());
    checks.push(Check { name: "diagnostic_reads_devices_and_settings", pass: Some(has("keyboard") && has("mouse")),
        detail: format!("{} devices ({} keyboards, {} mice); Raw Input delivered (keyboard, mouse): {:?}; {}", devices.len(), devices.iter().filter(|d| d.kind == "keyboard").count(),
            devices.iter().filter(|d| d.kind == "mouse").count(), crate::keyhook::gate::raw_registered(), super::diagnose::touchpad_settings()) });
}

/// Data isolation (owner, Milestone 2 review): a test mode started without its own data folder, or pointed at the
/// person's own folder, must refuse before writing anything.
fn data_isolation(scratch: &std::path::Path, checks: &mut Vec<Check>) {
    let normal = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("EsyAI").join("EsyPilot");
    let stamp = |p: &std::path::Path| std::fs::read_dir(p).map(|d| d.flatten().map(|e| (e.file_name(), e.metadata().ok().and_then(|m| m.modified().ok()))).collect::<Vec<_>>()).ok();
    let before = stamp(&normal);
    let mut lines = Vec::new();
    let mut ok = true;
    for (case, dir) in [("unset", None), ("the person's folder", Some(normal.clone())), ("inside it", Some(normal.join("logs")))] {
        let out = scratch.join(format!("isolation-{}.json", lines.len()));
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap_or_default());
        cmd.args(["--self-test", &out.to_string_lossy()]);
        match &dir {
            Some(d) => { cmd.env("ESYPILOT_DATA_DIR", d); }
            None => { cmd.env_remove("ESYPILOT_DATA_DIR"); }
        }
        let code = match cmd.spawn() {
            Ok(mut child) => {
                let end = Instant::now() + std::time::Duration::from_secs(10);
                loop {
                    if let Ok(Some(st)) = child.try_wait() {
                        break st.code();
                    }
                    if Instant::now() >= end {
                        let _ = child.kill(); // this test's own child, which should have refused
                        break None;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            Err(_) => None,
        };
        let refused = code == Some(5) && !out.exists();
        ok &= refused;
        lines.push(format!("{case}: exit {code:?}, refused {refused}"));
    }
    let untouched = stamp(&normal) == before;
    checks.push(Check { name: "tests_refuse_the_persons_data_folder", pass: Some(ok && untouched),
        detail: format!("{}; the person's folder ({}) unchanged: {untouched}; this run's own folder: {}", lines.join("; "), if before.is_some() { "exists" } else { "absent" }, crate::data_dir().display()) });
}

fn median_range(t: &[u128]) -> String {
    let mut v = t.to_vec();
    v.sort();
    format!("median {} ms (range {} to {})", v.get(v.len() / 2).copied().unwrap_or(0), v.first().copied().unwrap_or(0), v.last().copied().unwrap_or(0))
}

/// Snapshots `hwnd` `n` times; the last snapshot (unredacted, for the checks) and the timings.
fn snaps(hwnd: isize, n: usize) -> Result<(snapshot::Snapshot, Vec<u128>), ToolError> {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..n {
        let s = uia::call(std::time::Duration::from_secs(10), move |u| snapshot::take(u, hwnd))?;
        times.push(s.ms);
        last = Some(s);
    }
    Ok((last.expect("n > 0"), times))
}

/// Writes the redacted snapshot to the run folder (D-031: real-app snapshots stay out of the repository).
fn keep_redacted(scratch: &std::path::Path, name: &str, s: &snapshot::Snapshot) {
    let mut r = s.clone();
    super::inspect::redact(&mut r);
    let _ = std::fs::write(scratch.join(name), serde_json::to_string_pretty(&r).unwrap_or_default());
}

fn close_window(h: isize, within: std::time::Duration) -> bool {
    use ::windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_CLOSE};
    let w = windows::hwnd(h);
    let _ = unsafe { PostMessageW(Some(w), WM_CLOSE, Default::default(), Default::default()) };
    let end = Instant::now() + within;
    while Instant::now() < end {
        if !unsafe { IsWindow(Some(w)) }.as_bool() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

fn real_apps(scratch: &std::path::Path, checks: &mut Vec<Check>) {
    use std::time::Duration;
    let mut add = |name: &'static str, pass: Option<bool>, detail: String| {
        info!("automation-test {name}: {pass:?} {detail}");
        checks.push(Check { name, pass, detail });
    };

    // File Explorer: a new window on the test's own folder.
    let folder = scratch.join("explorer-test");
    let names = ["Q3 report.txt", "notes.md", "prices.csv"];
    let made = std::fs::create_dir_all(&folder).is_ok() && names.iter().all(|n| std::fs::write(folder.join(n), "EsyPilot automation test").is_ok());
    let cabinet = |w: &windows::WindowInfo| w.class == "CabinetWClass";
    let before: Vec<isize> = windows::list().iter().filter(|w| cabinet(w)).map(|w| w.hwnd).collect();
    let shells = apps::running("explorer.exe");
    let started = made && std::process::Command::new("explorer.exe").arg(&folder).spawn().is_ok();
    let mut mine = None;
    let end = Instant::now() + Duration::from_secs(15);
    while started && Instant::now() < end && mine.is_none() {
        mine = windows::list().into_iter().find(|w| cabinet(w) && !before.contains(&w.hwnd));
        std::thread::sleep(Duration::from_millis(200));
    }
    match mine {
        Some(w) => {
            std::thread::sleep(Duration::from_millis(1500)); // the item list fills in after the window appears
            match snaps(w.hwnd, 5) {
                Ok((s, times)) => {
                    // Explorer hides the extensions of known file types unless the person has chosen to show them.
                    let stem = |n: &str| n.rsplit_once('.').map_or(n, |(a, _)| a).to_string();
                    let listed: Vec<&str> = names.iter().copied().filter(|n| s.nodes.iter().any(|x| x.role == "list item" && (x.name == *n || x.name == stem(n)))).collect();
                    let mut sorted = times.clone();
                    sorted.sort();
                    keep_redacted(scratch, "explorer-snapshot.json", &s);
                    add("real_explorer_snapshot", Some(listed.len() == names.len() && sorted[sorted.len() / 2] < 1000),
                        format!("{} of {} elements kept{}; test files listed {listed:?}; {} (target under 1 s)", s.nodes.len(), s.seen, if s.truncated { ", cut at the limit" } else { "" }, median_range(&times)));
                }
                Err(e) => add("real_explorer_snapshot", Some(false), format!("{e:?}")),
            }
            let closed = close_window(w.hwnd, Duration::from_secs(5));
            let after = apps::running("explorer.exe");
            let others_open = before.iter().all(|h| unsafe { ::windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(windows::hwnd(*h))) }.as_bool());
            add("real_explorer_closed_only_its_window", Some(closed && shells.iter().all(|p| after.contains(p)) && others_open),
                format!("its window closed: {closed}; the shell still running: {}; the {} Explorer windows open before are still open: {others_open}", shells.iter().all(|p| after.contains(p)), before.len()));
        }
        None => add("real_explorer_snapshot", Some(false), "no new File Explorer window appeared (it may have opened as a tab in an existing window, which the test leaves alone)".into()),
    }

    // Excel: its own instance (/x), the test's own file, read only (/r).
    let Some(excel) = apps::app_paths().into_iter().find(|a| a.name.eq_ignore_ascii_case("excel")) else {
        add("real_excel_snapshot", None, "Excel is not installed".into());
        return;
    };
    let csv = scratch.join("excel-test.csv");
    let _ = std::fs::write(&csv, "Item,Amount\r\nPaper,12\r\nInk,30\r\n");
    let others = apps::running("excel.exe");
    let mut child = match std::process::Command::new(&excel.id).args(["/x", "/r"]).arg(&csv).spawn() {
        Ok(c) => c,
        Err(e) => return add("real_excel_snapshot", Some(false), format!("Excel did not start: {e}")),
    };
    let pid = child.id();
    let t = Instant::now();
    let mut main = None;
    while t.elapsed() < Duration::from_secs(45) && main.is_none() {
        main = windows::of_process(pid).into_iter().find(|w| w.class == "XLMAIN");
        std::thread::sleep(Duration::from_millis(250));
    }
    let shown_ms = t.elapsed().as_millis();
    match &main {
        Some(w) => {
            std::thread::sleep(Duration::from_millis(2000)); // the ribbon and the sheet finish loading
            match snaps(w.hwnd, 3) {
                Ok((s, times)) => {
                    let ribbon = s.nodes.iter().any(|n| n.role == "tab item" && n.name == "Home");
                    let cell = s.nodes.iter().any(|n| n.name.contains("Paper") || n.value.as_deref().is_some_and(|v| v.contains("Paper")));
                    keep_redacted(scratch, "excel-snapshot.json", &s);
                    add("real_excel_snapshot", Some(ribbon && w.pid == pid),
                        format!("window in {shown_ms} ms; {} of {} elements kept{}; ribbon Home tab found: {ribbon}; a cell of the test file in the snapshot: {cell}; {}",
                            s.nodes.len(), s.seen, if s.truncated { ", cut at the limit" } else { "" }, median_range(&times)));
                }
                Err(e) => add("real_excel_snapshot", Some(false), format!("{e:?}")),
            }
        }
        None => add("real_excel_snapshot", Some(false), format!("no Excel window for process {pid} within 45 s")),
    }
    // Quit only this instance: close its window, then wait; force only this process if it does not end.
    let closed = main.as_ref().is_some_and(|w| close_window(w.hwnd, Duration::from_secs(10)));
    let mut ended = false;
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if matches!(child.try_wait(), Ok(Some(_))) {
            ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let forced = !ended && child.kill().is_ok();
    let _ = child.wait();
    let after = apps::running("excel.exe");
    add("real_excel_quit_only_its_instance", Some(closed && ended && others.iter().all(|p| after.contains(p))),
        format!("window closed: {closed}; process ended by itself: {ended}{}; Excel processes running before (left alone): {}", if forced { " (ended by the test, its own process only)" } else { "" }, others.len()));
}

/// This process's private working set in bytes.
fn own_private_ws() -> usize {
    use ::windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    let ok = unsafe { GetProcessMemoryInfo(::windows::Win32::System::Threading::GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb) };
    if ok.is_ok() { c.PrivateWorkingSetSize } else { 0 }
}

fn median_mb(mut v: Vec<usize>) -> f64 {
    v.sort();
    v.get(v.len() / 2).copied().unwrap_or(0) as f64 / 1_048_576.0
}
