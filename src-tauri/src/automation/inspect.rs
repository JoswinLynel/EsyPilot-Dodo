//! `esypilot --inspect <process id | app id> <out.json> [rounds]`: the developer inspector (D-030, D-031). Read only.
//! Writes a pruned snapshot of one window, chosen by process id or app user model id, never by title. Content text is
//! always redacted: control labels stay, everything a person wrote or owns (titles, cell values, file names, email
//! subjects, field contents) becomes its length. It starts nothing else of EsyPilot and opens no data.
use super::error::ToolError;
use super::snapshot::{self, Snapshot};
use super::{apps, uia, windows as wins};
use serde_json::json;
use std::time::Duration;

/// Roles whose names are interface labels, kept as they are. Every other name, and every value, is redacted.
/// Known gap: a button can carry content as its label (Explorer's address bar buttons are folder names).
pub const LABEL_ROLES: &[&str] = &[
    "button", "split button", "menu", "menu bar", "menu item", "check box", "radio button", "combo box", "tool bar", "tab",
    "header", "header item", "scroll bar", "slider", "spinner", "progress bar", "separator", "thumb", "group", "app bar",
];

fn mask(t: &str) -> String {
    if t.is_empty() { String::new() } else { format!("[text, {} chars]", t.chars().count()) }
}

/// Words of content: split on spaces and quotes, at least 4 characters, plus a file name's stem.
fn words(text: &str, out: &mut Vec<String>) {
    for w in text.split(|c: char| c.is_whitespace() || "\"'()[]<>,;:|«»“”‘’".contains(c)) {
        let w = w.trim_matches(|c: char| c == '.' || c == '-');
        if w.chars().count() >= 4 {
            out.push(w.to_string());
            if let Some((stem, _)) = w.rsplit_once('.') {
                if stem.chars().count() >= 4 {
                    out.push(stem.to_string());
                }
            }
        }
    }
}

/// Masks every content word inside `t`, keeping the rest: `Refresh "Budget 2026" (F5)` → `Refresh "[text, 6 chars] [text, 4 chars]" (F5)`.
fn scrub(t: &str, content: &[String]) -> String {
    let mut t = t.to_string();
    for w in content {
        if t.contains(w.as_str()) {
            t = t.replace(w.as_str(), &mask(w));
        }
    }
    t
}

pub fn redact(s: &mut Snapshot) {
    // First every content text (names that are not labels, all values, the window title among them) is collected, so
    // that its words can be masked where a label or automation id repeats them (Excel names ids after the file,
    // Explorer's buttons quote the folder).
    let mut content = Vec::new();
    for n in &s.nodes {
        if !LABEL_ROLES.contains(&n.role) {
            words(&n.name, &mut content);
        }
        if let Some(v) = &n.value {
            words(v, &mut content);
        }
    }
    content.sort_by_key(|w| std::cmp::Reverse(w.len())); // longest first, so "excel-test.csv" goes before "excel-test"
    content.dedup();
    for n in &mut s.nodes {
        n.name = if LABEL_ROLES.contains(&n.role) { scrub(&n.name, &content) } else { mask(&n.name) };
        n.value = n.value.as_deref().map(mask);
        n.automation_id = scrub(&n.automation_id, &content);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &'static str, name: &str, aid: &str, value: Option<&str>) -> snapshot::Node {
        snapshot::Node { id: String::new(), depth: 0, role, name: name.into(), automation_id: aid.into(), class: String::new(), rect: [0; 4],
            enabled: true, offscreen: false, focused: false, password: false, patterns: vec![], value: value.map(str::to_string), state: None }
    }

    #[test]
    fn labels_stay_and_content_goes_everywhere() {
        let mut s = Snapshot { hwnd: 0, pid: 0, selectors: vec![], seen: 0, truncated: false, ms: 0, nodes: vec![
            node("window", "Budget 2026.xlsx - Excel", "", None),
            node("button", "Save", "FileSave", None),
            node("button", "Refresh \"Budget 2026\" (F5)", "", None),
            node("tab", "Budget 2026", "Budget 2026.xlsx", None),
            node("data item", "Paper", "", Some("Paper")),
            node("edit", "To", "", Some("dana@example.com")),
        ]};
        redact(&mut s);
        let text = serde_json::to_string(&s).unwrap();
        for leak in ["Budget", "2026", "Paper", "dana@example.com", "xlsx"] {
            assert!(!text.contains(leak), "{leak} leaked: {text}");
        }
        assert_eq!(s.nodes[1].name, "Save");
        assert_eq!(s.nodes[1].automation_id, "FileSave");
        assert_eq!(s.nodes[2].name, "Refresh \"[text, 6 chars] 2026\" (F5)".replace("2026", "[text, 4 chars]"));
        assert_eq!(s.nodes[4].value.as_deref(), Some("[text, 5 chars]"));
    }
}

/// The top window of a process id, or the first shown window whose app user model id matches.
pub fn find_target(target: &str) -> Result<wins::WindowInfo, ToolError> {
    let found = match target.parse::<u32>() {
        Ok(pid) => wins::of_process(pid).into_iter().next(),
        Err(_) => wins::list().into_iter().find(|w| apps::window_app_id(wins::hwnd(w.hwnd)).is_some_and(|id| id.eq_ignore_ascii_case(target))),
    };
    found.ok_or_else(|| ToolError::NotFound(format!("no shown window for {target}")))
}

/// Snapshots the window `rounds` times (the first is often slower: WebView2 and Office build their trees on demand)
/// and returns the redacted last one with the timings.
pub fn inspect(target: &str, rounds: usize) -> Result<serde_json::Value, ToolError> {
    let w = find_target(target)?;
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..rounds.max(1) {
        let h = w.hwnd;
        let s = uia::call(Duration::from_secs(10), move |u| snapshot::take(u, h))?;
        times.push(s.ms);
        last = Some(s);
    }
    let mut s = last.expect("at least one round");
    redact(&mut s);
    Ok(json!({
        "redacted": true,
        "program": w.image.rsplit('\\').next().unwrap_or(""),
        "class": w.class,
        "pid": w.pid,
        "snapshot_ms": times,
        "snapshot": s,
    }))
}

pub fn run(args: &[String]) -> i32 {
    let (Some(target), Some(out)) = (args.first(), args.get(1)) else {
        eprintln!("usage: esypilot --inspect <process id | app id> <out.json> [rounds]");
        return 2;
    };
    let rounds = args.get(2).and_then(|r| r.parse().ok()).unwrap_or(3);
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let (code, body) = match inspect(target, rounds) {
        Ok(v) => (0, v),
        Err(e) => (1, json!({ "error": e })),
    };
    match std::fs::write(out, serde_json::to_string_pretty(&body).unwrap_or_default()) {
        Ok(()) => code,
        Err(e) => {
            eprintln!("could not write {out}: {e}");
            1
        }
    }
}
