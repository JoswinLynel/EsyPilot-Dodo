//! The input diagnostic (owner's request, 21 December 2026): witnesses beside EsyPilot's own watchers, so the manual
//! interruption test can show where the person's input is lost.
//! - Windows' own state: whether Shift or a mouse button is down, and where the pointer is, checked every 10 ms.
//! - The test window's own record of the input it receives (`fixture.ps1 -Witness`).
//! - The hooks' and Raw Input's timeline (`keyhook::gate::trace_start`).
//! Diagnostic only: nothing here stops or starts automation, and the test's success criteria are unchanged. Keys are kept
//! only as Shift, Enter, Esc, Ctrl, Alt, Win or other, never which character.
use crate::keyhook::gate::{self, Ev};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One watching window, from `start` to `finish`.
pub struct Watch {
    t0: f64,
    stop: Arc<AtomicBool>,
    poll: std::thread::JoinHandle<Vec<Ev>>,
    witness: Option<PathBuf>,
}

impl Watch {
    pub fn start(witness: Option<&Path>) -> Watch {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let poll = std::thread::spawn(move || poll(&s));
        gate::trace_start();
        Watch { t0: gate::qpc_ms(), stop, poll, witness: witness.map(PathBuf::from) }
    }

    /// Everything every watcher and witness saw, in time order, in milliseconds from the start.
    pub fn finish(self) -> Vec<Ev> {
        let t1 = gate::qpc_ms();
        let mut evs = gate::trace_stop();
        self.stop.store(true, SeqCst);
        evs.extend(self.poll.join().unwrap_or_default());
        if let Some(w) = &self.witness {
            std::thread::sleep(Duration::from_millis(150)); // the test window writes its notes as they happen; let the last land
            evs.extend(witness(w, self.t0, t1));
        }
        for e in &mut evs {
            e.ms = ((e.ms - self.t0) * 10.0).round() / 10.0;
        }
        evs.sort_by(|a, b| a.ms.total_cmp(&b.ms));
        evs
    }
}

/// Windows' key and button state and the pointer position, every 10 ms (in practice every 10 to 16 ms). Notes changes only.
/// A press shorter than that (a program's) is caught by Windows' "pressed since the last check" bit, which another
/// program checking the same key can take first, so a short press may still be missed; a person's press lasts longer.
fn poll(stop: &AtomicBool) -> Vec<Ev> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON, VK_SHIFT};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    // (down now, pressed since the last check)
    let state = || [VK_SHIFT, VK_LBUTTON, VK_RBUTTON].map(|k| { let v = unsafe { GetAsyncKeyState(k.0 as i32) }; (v < 0, v & 1 != 0) });
    let pos = || {
        let mut p = windows::Win32::Foundation::POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        (p.x, p.y)
    };
    let ev = |by, kind, down, key| Ev { ms: gate::qpc_ms(), by, kind, down, injected: false, device: 0, key, extra: 0, delta: None };
    let mut last = state().map(|s| s.0);
    let mut at = pos();
    let mut out = Vec::new();
    while !stop.load(SeqCst) && out.len() < 5000 {
        std::thread::sleep(Duration::from_millis(10));
        for (i, (down, since)) in state().into_iter().enumerate() {
            let (kind, key) = if i == 0 { ("key", "Shift") } else { ("click", "") };
            if down != last[i] {
                out.push(ev("key state", kind, Some(down), key));
            } else if !down && since {
                // Pressed and released between two checks.
                out.push(ev("key state", kind, Some(true), key));
                out.push(ev("key state", kind, Some(false), key));
            }
            last[i] = down;
        }
        let p = pos();
        if p != at {
            out.push(ev("pointer position", "move", None, ""));
            at = p;
        }
    }
    out
}

/// The test window's notes between `t0` and `t1` (lines `ms,kind,down|up,key`).
fn witness(path: &Path, t0: f64, t1: f64) -> Vec<Ev> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| {
        let mut f = l.trim_start_matches('\u{feff}').split(',');
        let ms: f64 = f.next()?.parse().ok()?;
        let kind = match f.next()? { "key" => "key", "click" => "click", "move" => "move", "front" => "in front", _ => return None };
        let down = match f.next()? { "down" => Some(true), "up" => Some(false), _ => None };
        let key = match f.next().unwrap_or("") { "Shift" => "Shift", "Enter" => "Enter", "Esc" => "Esc", "Ctrl" => "Ctrl", "Alt" => "Alt", "Win" => "Win", "other" => "other", _ => "" };
        (ms >= t0 && ms <= t1).then_some(Ev { ms, by: "test window", kind, down, injected: false, device: 0, key, extra: 0, delta: None })
    }).collect()
}

const HOOKS: [&str; 2] = ["keyboard hook", "mouse hook"];
const RAW: [&str; 2] = ["Raw Input, with a device", "Raw Input, no device"];

/// Per kind of action, how many times each watcher and witness saw it, when first, and where it got to.
pub fn summary(evs: &[Ev]) -> String {
    let count = |by: &str, f: &dyn Fn(&Ev) -> bool| {
        let hits: Vec<&Ev> = evs.iter().filter(|e| e.by == by && f(e)).collect();
        (hits.len(), hits.first().map(|e| e.ms))
    };
    let shift = |e: &Ev| e.kind == "key" && e.key == "Shift" && e.down == Some(true);
    let other_key = |e: &Ev| e.kind == "key" && e.key != "Shift" && e.down == Some(true);
    let press = |e: &Ev| e.kind == "click" && e.down == Some(true);
    let moved = |e: &Ev| e.kind == "move";
    let rows: [(&str, &dyn Fn(&Ev) -> bool, [&str; 5]); 4] = [
        ("Shift pressed", &shift, ["keyboard hook", RAW[0], RAW[1], "key state", "test window"]),
        ("button pressed", &press, ["mouse hook", RAW[0], RAW[1], "key state", "test window"]),
        ("pointer moved", &moved, ["mouse hook", RAW[0], RAW[1], "pointer position", "test window"]),
        ("other key pressed", &other_key, ["keyboard hook", RAW[0], RAW[1], "", "test window"]),
    ];
    let mut parts = Vec::new();
    for (label, f, watchers) in rows {
        let seen: Vec<(&str, usize, Option<f64>)> = watchers.iter().filter(|w| !w.is_empty()).map(|w| { let (n, t) = count(w, f); (*w, n, t) }).collect();
        let by = |names: &[&str]| seen.iter().any(|(w, n, _)| names.contains(w) && *n > 0);
        let esypilot = by(&HOOKS) || by(&RAW);
        let windows = by(&["key state", "pointer position"]);
        let app = by(&["test window"]);
        let got_to = match (esypilot, windows || app) {
            (true, _) => "reached EsyPilot",
            (false, true) => "reached Windows but none of EsyPilot's watchers",
            (false, false) => "seen by no watcher or witness",
        };
        let list: Vec<String> = seen.iter().map(|(w, n, t)| match t { Some(t) => format!("{w} {n} (first at {t:.0} ms)"), None => format!("{w} 0") }).collect();
        parts.push(format!("{label}: {got_to}; {}", list.join(", ")));
    }
    let programs = evs.iter().filter(|e| HOOKS.contains(&e.by) && e.injected).count();
    let front: Vec<String> = evs.iter().filter(|e| e.kind == "in front").map(|e| format!("{} at {:.0} ms", if e.down == Some(true) { "came to the front" } else { "left the front" }, e.ms)).collect();
    parts.push(format!("hook events Windows marked as sent by a program: {programs}"));
    if !front.is_empty() {
        parts.push(format!("test window {}", front.join(", ")));
    }
    parts.join(" | ")
}

/// How the mouse hook compares with Windows' own record and with Raw Input over one watching window (the mouse check,
/// owner, 21 December 2026). Counts only.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct MouseTally {
    /// Button presses in Windows' button state, and how many had no mouse-hook press in the 30 ms before.
    pub presses: u64,
    pub presses_missed: u64,
    /// Button presses the test window received, and how many had no mouse-hook press in the 60 ms before.
    pub window_presses: u64,
    pub window_presses_missed: u64,
    /// Changes of the pointer position, and how many had no mouse-hook move in the 40 ms before.
    pub pointer_changes: u64,
    pub pointer_changes_missed: u64,
    /// Raw Input pointer moves, and those with no mouse-hook move within 20 ms, split by whether they moved at all.
    pub raw_moves: u64,
    pub raw_only_still: u64,
    pub raw_only_moving: u64,
}

impl MouseTally {
    pub fn add(&mut self, o: &MouseTally) {
        self.presses += o.presses;
        self.presses_missed += o.presses_missed;
        self.window_presses += o.window_presses;
        self.window_presses_missed += o.window_presses_missed;
        self.pointer_changes += o.pointer_changes;
        self.pointer_changes_missed += o.pointer_changes_missed;
        self.raw_moves += o.raw_moves;
        self.raw_only_still += o.raw_only_still;
        self.raw_only_moving += o.raw_only_moving;
    }

    pub fn describe(&self) -> String {
        format!("button presses in Windows' state {} (mouse hook missed {}); presses the test window received {} (missed {}); pointer position changes {} (missed {}); Raw Input pointer moves {}, of which {} had no hook move within 20 ms ({} of them with no movement, {} with movement)",
            self.presses, self.presses_missed, self.window_presses, self.window_presses_missed, self.pointer_changes, self.pointer_changes_missed,
            self.raw_moves, self.raw_only_still + self.raw_only_moving, self.raw_only_still, self.raw_only_moving)
    }
}

/// The person's mouse over one watching window: the tally, which devices Raw Input named, and the extra information
/// the hook and Raw Input carried. EsyPilot's own heartbeats and tagged events are left out.
pub fn mouse_agreement(evs: &[Ev], devices: &[gate::Device]) -> (String, MouseTally) {
    let times = |f: &dyn Fn(&Ev) -> bool| { let mut v: Vec<f64> = evs.iter().filter(|e| f(e)).map(|e| e.ms).collect(); v.sort_by(f64::total_cmp); v };
    // Is there a time in `ts` within [t + lo, t + hi]?
    let near = |ts: &[f64], t: f64, lo: f64, hi: f64| { let i = ts.partition_point(|&x| x < t + lo); i < ts.len() && ts[i] <= t + hi };
    let own = |e: &Ev| e.extra == gate::PROBE || e.extra == gate::TAG;
    let raw = |e: &Ev| e.by.starts_with("Raw Input") && !own(e);
    let hook_moves = times(&|e| e.by == "mouse hook" && e.kind == "move" && !own(e));
    let hook_presses = times(&|e| e.by == "mouse hook" && e.kind == "click" && e.down == Some(true) && !own(e));
    let presses = times(&|e| e.by == "key state" && e.kind == "click" && e.down == Some(true));
    let window_presses = times(&|e| e.by == "test window" && e.kind == "click" && e.down == Some(true));
    let pointer = times(&|e| e.by == "pointer position");
    let raw_moves: Vec<&Ev> = evs.iter().filter(|e| raw(e) && e.kind == "move").collect();
    let raw_only: Vec<&&Ev> = raw_moves.iter().filter(|e| !near(&hook_moves, e.ms, -20.0, 20.0)).collect();
    let still = raw_only.iter().filter(|e| matches!(e.delta, Some((0, 0)))).count() as u64;
    let t = MouseTally {
        presses: presses.len() as u64,
        presses_missed: presses.iter().filter(|&&p| !near(&hook_presses, p, -30.0, 2.0)).count() as u64,
        window_presses: window_presses.len() as u64,
        window_presses_missed: window_presses.iter().filter(|&&p| !near(&hook_presses, p, -60.0, 2.0)).count() as u64,
        pointer_changes: pointer.len() as u64,
        pointer_changes_missed: pointer.iter().filter(|&&p| !near(&hook_moves, p, -40.0, 2.0)).count() as u64,
        raw_moves: raw_moves.len() as u64,
        raw_only_still: still,
        raw_only_moving: raw_only.len() as u64 - still,
    };
    let mut by_device = std::collections::BTreeMap::<String, usize>::new();
    for e in evs.iter().filter(|e| raw(e) && matches!(e.kind, "move" | "click")) {
        let name = if e.device == 0 { "no device".to_string() } else {
            devices.iter().find(|d| d.handle == e.device).map(|d| format!("{} {} ({:#x})", d.kind, d.name, d.handle)).unwrap_or_else(|| format!("a device not in the list ({:#x})", e.device))
        };
        *by_device.entry(name).or_default() += 1;
    }
    let extras = |f: &dyn Fn(&Ev) -> bool| {
        let mut m = std::collections::BTreeMap::<usize, usize>::new();
        for e in evs.iter().filter(|e| f(e)) { *m.entry(e.extra).or_default() += 1; }
        m.iter().map(|(x, n)| format!("{x:#x} ({n})")).collect::<Vec<_>>().join(", ")
    };
    let hook_hw = |e: &Ev| e.by == "mouse hook" && !e.injected && !own(e);
    let hook_prog = evs.iter().filter(|e| e.by == "mouse hook" && e.injected && !own(e)).count();
    let s = format!("{}; Raw Input mouse events by device: {}; extra information on the hook's hardware events: {}; on Raw Input's events: {}; hook events Windows marked as sent by a program: {hook_prog}",
        t.describe(), if by_device.is_empty() { "none".into() } else { by_device.iter().map(|(d, n)| format!("{d}: {n}")).collect::<Vec<_>>().join(", ") },
        extras(&hook_hw), extras(&|e| raw(e) && matches!(e.kind, "move" | "click")));
    (s, t)
}

/// The precision touchpad settings that decide whether Windows ignores the touchpad while keys are typed.
pub fn touchpad_settings() -> String {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let read = |name: &str| {
        let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let (mut v, mut size) = (0u32, 4u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad"), windows::core::PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut size)) }
            .ok().ok().map(|_| v)
    };
    let sensitivity = match read("AAPThreshold") {
        Some(0) => "most sensitive (no delay after typing)".to_string(),
        Some(1) => "high sensitivity".into(),
        Some(2) => "medium sensitivity (ignores the touchpad briefly after typing)".into(),
        Some(3) => "low sensitivity".into(),
        Some(v) => format!("value {v}"),
        None => "not set".into(),
    };
    format!("touchpad sensitivity: {sensitivity}; stays on with a mouse connected: {:?}", read("LeaveOnWithMouse"))
}

/// Which of EsyPilot's watchers answer a heartbeat right now, in words.
pub fn alive() -> String {
    let a = gate::who_answers(Duration::from_millis(200));
    let names = ["keyboard hook", "mouse hook", "Raw Input"];
    let dead: Vec<&str> = (0..3).filter(|&i| !a[i]).map(|i| names[i]).collect();
    let fg = super::windows::info(super::windows::hwnd(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize));
    let front = Path::new(&fg.image).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "nothing readable".into());
    format!("{} (in front: {front}, elevated {})", if dead.is_empty() { "all three".to_string() } else { format!("all but {}", dead.join(" and ")) }, fg.elevated)
}

/// Can another program's low-level hook hide a key or a pointer move from Raw Input on this PC? EsyPilot sends a
/// marked key release of an unassigned key and a marked move of one pixel and back, first alone, then while a helper
/// process (`--swallow-marked`, standing in for another program) swallows them in its own hooks, which Windows calls
/// before EsyPilot's. The person need not do anything. These are injected events standing in for a device's. Call it
/// with another program's window in front: while an EsyPilot window is, keys reach no keyboard hook at all (D-027).
pub fn hook_order_check(scratch: &Path) -> String {
    const TIMES: u64 = 3;
    let send = || {
        let before = gate::marked_counts();
        let mut sent = true;
        for _ in 0..TIMES {
            sent &= gate::send_marked();
            std::thread::sleep(Duration::from_millis(200));
        }
        let after = gate::marked_counts();
        (sent, [0, 1, 2, 3].map(|i| after[i] - before[i]))
    };
    // EsyPilot's hooks as they were, then installed again as every typing session does, so the check starts clean.
    let was = alive();
    let reinstalled = gate::reinstall();
    let beat = alive();
    let alone = send();
    let ready = scratch.join("swallow-ready.txt");
    let _ = std::fs::remove_file(&ready);
    let mut child = match std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--swallow-marked", "5"]).arg(&ready).spawn() {
        Ok(c) => c,
        Err(e) => return format!("the helper did not start: {e}"),
    };
    let end = Instant::now() + Duration::from_secs(5);
    while !ready.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let with = ready.exists().then(send);
    let end = Instant::now() + Duration::from_secs(10);
    while !matches!(child.try_wait(), Ok(Some(_))) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Ok(None) = child.try_wait() {
        let _ = child.kill(); // only the helper this check started
    }
    let Some(with) = with else { return "the helper did not install its hooks within 5 s".into() };
    let can = |w: u64| if w == 0 { "CAN" } else { "cannot" };
    let fair = alone.0 && with.0 && alone.1 == [TIMES, 2 * TIMES, TIMES, 2 * TIMES] && with.1[0] == 0 && with.1[1] == 0;
    let (a, w) = (alone.1, with.1);
    format!(
        "watchers answering a heartbeat before the check: {was}; hooks installed again: {reinstalled}, then answering: {beat}. {TIMES} marked key releases and {} marked moves, alone: keyboard hook saw {} keys, Raw Input {}; mouse hook saw {} moves, Raw Input {}. With another program's hook swallowing them: keyboard hook {}, Raw Input {}; mouse hook {}, Raw Input {}. {}",
        2 * TIMES, a[0], a[2], a[1], a[3], w[0], w[2], w[1], w[3],
        if fair { format!("So on this PC another program's keyboard hook {} hide a key from Raw Input, and its mouse hook {} hide a pointer move from it", can(w[2]), can(w[3])) }
        else { "The check was not clean (events not sent, or not seen when alone, or not swallowed), so it shows nothing either way".into() }
    )
}
