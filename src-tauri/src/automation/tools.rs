//! The control tools (Milestone 2 plan, section 5): every action finds its element again, is classified on the concrete
//! target, checked against the person's grants, shown to the agent cursor, done through a UI Automation pattern, and
//! read back. Consequential actions need an `Approval`. Which other actions the person is asked about is `agent::rules`.
use super::error::ToolError;
use super::permits::Permits;
use super::snapshot::{self, FoundBy, Selector};
use super::{uia, windows as wins};
use serde::Serialize;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::BSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Accessibility::*;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// R0: reading.
    Read,
    /// R1: can be undone, such as typing into a draft.
    Reversible,
    /// R2: has an effect outside, such as sending or deleting. Needs the person's approval every time.
    Consequential,
    /// R3: never offered, such as typing a password.
    NotAllowed,
}

/// The person's yes to one action, bound to what the card showed (D-012): the control's label and everything filled in,
/// ticked or selected in its window. It is compared again just before the action, and a yes to anything else is no yes.
#[derive(Clone, Copy, Debug)]
pub struct Approval {
    stamp: u64,
}

impl Approval {
    /// Only for `agent::tools`, once the person has said yes to the card with this stamp.
    pub fn of(stamp: u64) -> Self {
        Approval { stamp }
    }

    pub fn holds(&self, label: &str, raw: &[snapshot::Raw]) -> Result<(), ToolError> {
        if stamp(label, &filled(raw)) == self.stamp { Ok(()) } else { Err(ToolError::Denied(CHANGED.into())) }
    }
}

const CHANGED: &str = "the window changed after you approved this, so nothing was done";

pub fn stamp(label: &str, filled: &[(String, String)]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (label, filled).hash(&mut h);
    h.finish()
}

fn is_typed(r: &snapshot::Raw) -> bool {
    [UIA_EditControlTypeId.0, UIA_DocumentControlTypeId.0, UIA_ComboBoxControlTypeId.0].contains(&r.control_type)
}

/// What is filled in, ticked and selected in a window: labels and contents. Never password fields.
fn filled(raw: &[snapshot::Raw]) -> Vec<(String, String)> {
    raw.iter().filter_map(|r| {
        if unsafe { r.el.CachedIsPassword() }.is_ok_and(|b| b.as_bool()) {
            return None;
        }
        if is_typed(r) {
            return Some((r.name.clone(), unsafe { text_upto(&r.el, 100_000) }));
        }
        snapshot::state(&r.el).filter(|s| *s != "not selected").map(|s| (r.name.clone(), s.to_string()))
    }).collect()
}

/// A control as it is now, before anything is done to it: what the asking rules and the card need.
#[derive(Clone, Debug)]
pub struct Seen {
    pub target: Target,
    pub text: String,
    /// It has the keyboard focus with nothing selected in it, so typing adds and replaces nothing.
    pub at_caret: bool,
    /// A combo box with fixed items: nothing can be typed into it.
    pub choice: bool,
    pub filled: Vec<(String, String)>,
    /// The plain texts of the dialog or window it is in, such as a dialog's question.
    pub around: Vec<String>,
}

pub fn look(permits: &Permits, sel: &Selector) -> Result<Seen, ToolError> {
    let (permits, sel) = (permits.clone(), sel.clone());
    uia::call(DEADLINE, move |u| unsafe {
        let raw = snapshot::read_tree(u, sel.hwnd, snapshot::MAX_DEPTH)?;
        let (el, _) = snapshot::find_in(&raw, &sel)?;
        let target = target_of(&el, sel.pid);
        gate(&permits, &sel, &Kind::Read, &target, false)?;
        let unselected = || {
            let ranges = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?.GetSelection()?;
            (0..ranges.Length()?).try_fold(true, |all, i| Ok::<_, windows::core::Error>(all && ranges.GetElement(i)?.GetText(1)?.is_empty()))
        };
        let at_caret = el.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) && unselected().unwrap_or(false);
        let at = raw.iter().find(|r| r.el == el);
        let choice = at.is_some_and(|at| at.control_type == UIA_ComboBoxControlTypeId.0
            && !raw.iter().any(|r| r.control_type == UIA_EditControlTypeId.0 && r.path.starts_with(&at.path)));
        let all: Vec<_> = raw.iter().map(|r| (r.path.as_slice(), r.control_type, r.name.as_str())).collect();
        let around = texts_around(&all, at.map_or(&[], |r| &r.path));
        Ok(Seen { target, text: text_of(&el), at_caret, choice, filled: filled(&raw), around })
    })
}

/// The title and texts of the innermost window around `at` that has any: a dialog is read by its own question, not by the labels of
/// the window it belongs to.
fn texts_around(all: &[(&[usize], i32, &str)], at: &[usize]) -> Vec<String> {
    let under = |path: &[usize]| -> Vec<String> { all.iter().filter(|(p, t, n)| !n.is_empty() && (*p == path || (*t == UIA_TextControlTypeId.0 && p.starts_with(path)))).map(|(.., n)| n.to_string()).collect() };
    let mut windows: Vec<&[usize]> = all.iter().filter(|(p, t, _)| *t == UIA_WindowControlTypeId.0 && at.starts_with(p)).map(|(p, ..)| *p).collect();
    windows.sort_by_key(|p| std::cmp::Reverse(p.len()));
    windows.into_iter().map(under).find(|t| !t.is_empty()).unwrap_or_else(|| under(&[]))
}

/// What is filled in, ticked and selected in a window, for a card about a menu command.
pub fn look_at_window(permits: &Permits, hwnd: isize) -> Result<Vec<(String, String)>, ToolError> {
    app_allowed(permits, hwnd)?;
    uia::call(DEADLINE, move |u| Ok(filled(&snapshot::read_tree(u, hwnd, snapshot::MAX_DEPTH)?)))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Read,
    Focus,
    SetText,
    Invoke,
    Toggle,
    Select,
    Expand,
    Type,
    /// A key chord such as "Enter" or "Ctrl+Enter".
    Keys(String),
    Click,
}

/// What the action is aimed at, as far as risk is concerned.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub name: String,
    pub automation_id: String,
    pub help: String,
    pub role: &'static str,
    pub password: bool,
    /// The program's file name, such as "olk.exe".
    pub app: String,
}

/// Words that make pressing a control consequential, in English, French and German. Matched as whole words.
const CONSEQUENTIAL: &[&str] = &[
    "send", "submit", "delete", "remove", "pay", "buy", "order", "purchase", "publish", "post", "confirm", "sign", "transfer",
    "envoyer", "soumettre", "supprimer", "payer", "acheter", "commander", "publier", "confirmer", "signer",
    "senden", "absenden", "löschen", "entfernen", "bezahlen", "kaufen", "bestellen", "veröffentlichen", "bestätigen", "unterschreiben",
];

/// Apps where Enter in a text box usually sends a message.
const MESSAGING: &[&str] = &["olk", "outlook", "teams", "ms-teams", "slack", "discord", "whatsapp", "telegram", "signal", "skype", "zoom", "thunderbird"];

pub fn consequential_word(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric()).find_map(|w| CONSEQUENTIAL.iter().copied().find(|c| *c == w))
}

/// Risk of this action on this target. Defence in depth, not a guarantee: label matching can miss.
pub fn classify(kind: &Kind, t: &Target) -> Risk {
    if t.password && *kind != Kind::Focus {
        return Risk::NotAllowed;
    }
    let presses = matches!(kind, Kind::Invoke | Kind::Click | Kind::Toggle | Kind::Select);
    let words = [&t.name, &t.automation_id, &t.help].iter().find_map(|s| consequential_word(s));
    if presses && words.is_some() {
        return Risk::Consequential;
    }
    if let Kind::Keys(chord) = kind {
        let enter = chord.to_lowercase().split('+').any(|k| k.trim() == "enter");
        let stem = t.app.to_lowercase();
        let stem = stem.trim_end_matches(".exe");
        let box_ = matches!(t.role, "edit" | "document" | "custom" | "pane" | "group");
        if enter && box_ && MESSAGING.iter().any(|m| stem == *m || stem.starts_with(m)) {
            return Risk::Consequential;
        }
        if enter && words.is_some() {
            return Risk::Consequential;
        }
    }
    match kind {
        Kind::Read | Kind::Focus => Risk::Read,
        _ => Risk::Reversible,
    }
}

/// Told before and after every action, for the agent cursor and Dodo (agent and tools, section 7).
#[derive(Serialize, Clone, Debug)]
pub enum ActionEvent {
    Started { rect: [i32; 4], kind: String },
    Finished { ok: bool, verified: bool },
}

static SINK: OnceLock<Box<dyn Fn(&ActionEvent) -> bool + Send + Sync>> = OnceLock::new();

/// `f` may take a moment, for the agent cursor to arrive, and says whether to go on.
pub fn set_sink(f: impl Fn(&ActionEvent) -> bool + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(f));
}

/// Announces an action and lets the cursor arrive first. What must hold when the action is done is checked (again) after
/// this.
pub fn begin(rect: [i32; 4], kind: String) -> Result<(), ToolError> {
    match SINK.get() {
        Some(f) if !f(&ActionEvent::Started { rect, kind }) => Err(ToolError::PersonActed("you stopped EsyPilot, so nothing was done".into())),
        _ => Ok(()),
    }
}

pub fn finished(ok: bool, verified: bool) {
    if let Some(f) = SINK.get() {
        f(&ActionEvent::Finished { ok, verified });
    }
}

/// What to check after pressing something.
#[derive(Clone, Debug)]
pub enum Expect {
    /// Nothing particular: the result says "done, not verified".
    Nothing,
    /// The text (value or name) of this element changes.
    TextChanges(Selector),
    /// A new window of the same app appears.
    WindowAppears,
    /// The pressed element (or its window) goes away.
    Gone,
}

#[derive(Clone, Debug)]
pub enum Action {
    Focus,
    SetText(String),
    Invoke(Expect),
    Toggle(bool),
    Select,
    Expand(bool),
    Read,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Done {
    pub verified: bool,
    /// What was read back after the action.
    pub observed: String,
    pub method: &'static str,
    pub found_by: FoundBy,
    pub risk: Risk,
}

const DEADLINE: Duration = Duration::from_secs(6);

/// Text of an element: its value, else its document text, else its name. Never for password fields.
pub unsafe fn text_of(el: &IUIAutomationElement) -> String {
    unsafe { text_upto(el, 4096) }
}

unsafe fn text_upto(el: &IUIAutomationElement, max: i32) -> String {
    unsafe {
        if el.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
            return String::new();
        }
        if let Ok(v) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            if let Ok(s) = v.CurrentValue() {
                return s.to_string();
            }
        }
        if let Ok(t) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
            if let Ok(s) = t.DocumentRange().and_then(|r| r.GetText(max)) {
                return s.to_string();
            }
        }
        el.CurrentName().map(|b| b.to_string()).unwrap_or_default()
    }
}

pub fn target_of(el: &IUIAutomationElement, pid: u32) -> Target {
    unsafe {
        Target {
            name: el.CurrentName().map(|b| b.to_string()).unwrap_or_default(),
            automation_id: el.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default(),
            help: el.CurrentHelpText().map(|b| b.to_string()).unwrap_or_default(),
            role: snapshot::role(el.CurrentControlType().map(|c| c.0).unwrap_or(0)),
            password: el.CurrentIsPassword().is_ok_and(|b| b.as_bool()),
            app: wins::process_info(pid).0.rsplit('\\').next().unwrap_or("").to_string(),
        }
    }
}

/// The checks every action passes before it runs: the app is granted, the risk allows it, the control is enabled.
pub fn gate(permits: &Permits, sel: &Selector, kind: &Kind, t: &Target, approved: bool) -> Result<Risk, ToolError> {
    app_allowed(permits, sel.hwnd)?;
    match classify(kind, t) {
        Risk::NotAllowed if t.password => Err(ToolError::PasswordField("EsyPilot never types into or reads password fields".into())),
        Risk::NotAllowed => Err(ToolError::Denied("this action is not allowed".into())),
        Risk::Consequential if !approved => Err(ToolError::Denied(format!(
            "\"{}\" has an effect outside this window, so it needs your approval first", if t.name.is_empty() { &t.automation_id } else { &t.name }))),
        r => Ok(r),
    }
}

pub fn app_allowed(permits: &Permits, hwnd: isize) -> Result<(), ToolError> {
    let app = super::apps::identity(hwnd);
    if permits.app(&app) { Ok(()) } else { Err(ToolError::Denied(format!("EsyPilot has not been allowed to use {}", if app.is_empty() { "this app" } else { &app }))) }
}

fn poll(within: Duration, mut f: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + within;
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn rect4(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

fn kind_of(a: &Action) -> Kind {
    match a {
        Action::Focus => Kind::Focus,
        Action::SetText(_) => Kind::SetText,
        Action::Invoke(_) => Kind::Invoke,
        Action::Toggle(_) => Kind::Toggle,
        Action::Select => Kind::Select,
        Action::Expand(_) => Kind::Expand,
        Action::Read => Kind::Read,
    }
}

/// Runs one control action on the element `sel` and reads back its effect.
pub fn act(permits: &Permits, sel: &Selector, action: Action, approval: Option<&Approval>) -> Result<Done, ToolError> {
    let (permits, sel_c) = (permits.clone(), sel.clone());
    let approval = approval.copied();
    uia::call(DEADLINE, move |u| {
        let raw = snapshot::read_tree(u, sel_c.hwnd, snapshot::MAX_DEPTH)?;
        let (el, found_by) = snapshot::find_in(&raw, &sel_c)?;
        let same = || approval.map_or(Ok(()), |a| a.holds(&target_of(&el, sel_c.pid).name, &snapshot::read_tree(u, sel_c.hwnd, snapshot::MAX_DEPTH)?));
        run_on(u, &permits, &sel_c, &el, found_by, action, approval.is_some(), &same)
    })
}

/// `same`: whether what was approved is still so, asked when the agent cursor has arrived.
fn run_on(u: &IUIAutomation2, permits: &Permits, sel: &Selector, el: &IUIAutomationElement, found_by: FoundBy, action: Action, approved: bool, same: &dyn Fn() -> Result<(), ToolError>) -> Result<Done, ToolError> {
    let kind = kind_of(&action);
    let t = target_of(el, sel.pid);
    let risk = gate(permits, sel, &kind, &t, approved)?;
    if kind != Kind::Read && !unsafe { el.CurrentIsEnabled() }.is_ok_and(|b| b.as_bool()) {
        return Err(ToolError::Disabled(format!("\"{}\" is disabled", t.name)));
    }
    let rect = unsafe { el.CurrentBoundingRectangle() }.unwrap_or_default();
    begin(rect4(rect), format!("{kind:?}"))?;
    let r = same().and_then(|_| unsafe { perform(u, sel, el, action) });
    finished(r.is_ok(), r.as_ref().is_ok_and(|d| d.0));
    let (verified, observed, method) = r?;
    Ok(Done { verified, observed, method, found_by, risk })
}

/// Moves the keyboard focus to an element, only in the window already in front: UI Automation's "set focus" can bring a
/// window forward after Windows refused it, which EsyPilot must not do (D-050).
pub unsafe fn set_focus(el: &IUIAutomationElement, window: isize) -> Result<(), ToolError> {
    if super::input::front() != wins::hwnd(window) {
        return Err(ToolError::ForegroundChanged("another window came to the front, so the focus was not moved".into()));
    }
    Ok(unsafe { el.SetFocus() }?)
}

unsafe fn perform(u: &IUIAutomation2, sel: &Selector, el: &IUIAutomationElement, action: Action) -> Result<(bool, String, &'static str), ToolError> {
    unsafe {
        match action {
            Action::Read => Ok((true, text_of(el), "read")),
            Action::Focus => {
                if !super::apps::focus_window(wins::hwnd(sel.hwnd)) {
                    return Err(ToolError::ForegroundChanged("the window could not be brought to the front, so the focus was not moved".into()));
                }
                set_focus(el, sel.hwnd)?;
                let ok = poll(Duration::from_millis(800), || el.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()));
                Ok((ok, format!("has keyboard focus: {ok}"), "focus"))
            }
            Action::SetText(text) => {
                let t = target_of(el, sel.pid);
                if super::excel::is_cell(&t.app, t.role, &t.name) {
                    let got = super::excel::enter(wins::hwnd(sel.hwnd), &t.name, &text)?;
                    return Ok((got == text, got, "Excel's own sheet"));
                }
                if t.app.eq_ignore_ascii_case("excel.exe") && t.automation_id == "FormulaBar" {
                    return Err(ToolError::Failed("Excel does not enter what is set here. Set the text of the cell itself.".into()));
                }
                let v: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId)
                    .map_err(|_| ToolError::Failed("this control has no value to set; the keyboard fallback is needed".into()))?;
                if v.CurrentIsReadOnly().is_ok_and(|b| b.as_bool()) {
                    return Err(ToolError::Disabled("this field is read-only".into()));
                }
                v.SetValue(&BSTR::from(text.as_str()))?;
                let got = v.CurrentValue().map(|b| b.to_string()).unwrap_or_default();
                // Apps keep their own kind of line break.
                let lines = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
                Ok((lines(&got) == lines(&text), got, "value pattern"))
            }
            Action::Invoke(expect) => {
                let p: IUIAutomationInvokePattern = el.GetCurrentPatternAs(UIA_InvokePatternId)
                    .map_err(|_| ToolError::Failed("this control cannot be pressed through UI Automation".into()))?;
                let watched = match &expect {
                    Expect::TextChanges(s) => Some((s.clone(), snapshot::find_again(u, s).map(|(e, _)| text_of(&e)).unwrap_or_default())),
                    _ => None,
                };
                let windows_before = wins::of_process(sel.pid).len();
                let method = press(el, &p)?;
                Ok(match expect {
                    Expect::Nothing => (false, "pressed; nothing was given to check".into(), method),
                    Expect::TextChanges(_) => {
                        let (s, before) = watched.unwrap();
                        let mut now = before.clone();
                        let ok = poll(Duration::from_secs(2), || {
                            now = snapshot::find_again(u, &s).map(|(e, _)| text_of(&e)).unwrap_or_default();
                            now != before
                        });
                        (ok, now, method)
                    }
                    Expect::WindowAppears => {
                        let mut n = windows_before;
                        let ok = poll(Duration::from_secs(3), || {
                            n = wins::of_process(sel.pid).len();
                            n > windows_before
                        });
                        (ok, format!("windows of the app: {windows_before} before, {n} after"), method)
                    }
                    Expect::Gone => {
                        let ok = poll(Duration::from_secs(3), || matches!(snapshot::find_again(u, sel), Err(ToolError::Stale(_))));
                        (ok, format!("gone: {ok}"), method)
                    }
                })
            }
            Action::Toggle(on) => {
                let p: IUIAutomationTogglePattern = el.GetCurrentPatternAs(UIA_TogglePatternId)
                    .map_err(|_| ToolError::Failed("this control cannot be switched".into()))?;
                for _ in 0..3 {
                    if (p.CurrentToggleState()? == ToggleState_On) == on {
                        break;
                    }
                    p.Toggle()?;
                }
                let state = p.CurrentToggleState()?;
                Ok(((state == ToggleState_On) == on, format!("on: {}", state == ToggleState_On), "toggle pattern"))
            }
            Action::Select => {
                let p: IUIAutomationSelectionItemPattern = el.GetCurrentPatternAs(UIA_SelectionItemPatternId)
                    .map_err(|_| ToolError::Failed("this item cannot be selected".into()))?;
                p.Select()?;
                let ok = poll(Duration::from_millis(800), || p.CurrentIsSelected().is_ok_and(|b| b.as_bool()));
                Ok((ok, format!("selected: {ok}"), "selection item pattern"))
            }
            Action::Expand(open) => {
                let p: IUIAutomationExpandCollapsePattern = el.GetCurrentPatternAs(UIA_ExpandCollapsePatternId)
                    .map_err(|_| ToolError::Failed("this control cannot be expanded".into()))?;
                if open { p.Expand()? } else { p.Collapse()? }
                let want = if open { ExpandCollapseState_Expanded } else { ExpandCollapseState_Collapsed };
                let ok = poll(Duration::from_millis(800), || p.CurrentExpandCollapseState().is_ok_and(|s| s == want));
                Ok((ok, format!("expanded: {}", p.CurrentExpandCollapseState().map(|s| s == ExpandCollapseState_Expanded).unwrap_or(false)), "expand collapse pattern"))
            }
        }
    }
}

/// Presses a control without waiting for what it does. A modal dialog opened by the press would otherwise hold the
/// UI Automation call (and the app's whole accessibility) until the dialog closed, as WinForms does.
/// A real Windows button gets its own click message, posted; anything else is invoked on a helper thread that is given
/// up to 1.5 s.
unsafe fn press(el: &IUIAutomationElement, p: &IUIAutomationInvokePattern) -> Result<&'static str, ToolError> {
    unsafe {
        let native = el.CurrentNativeWindowHandle().ok().filter(|h| !h.0.is_null());
        let is_button = el.CurrentControlType().is_ok_and(|c| c == UIA_ButtonControlTypeId);
        if let (Some(h), true) = (native, is_button) {
            let mut class = [0u16; 128];
            let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(h, &mut class) as usize;
            if String::from_utf16_lossy(&class[..n]).to_lowercase().contains("button") {
                windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(h), windows::Win32::UI::WindowsAndMessaging::BM_CLICK,
                    windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0))
                    .map_err(|e| ToolError::Failed(format!("the click could not be sent: {e}")))?;
                return Ok("button message");
            }
        }
        let agile = windows::core::AgileReference::new(p)?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let r = agile.resolve().and_then(|p| p.Invoke()).map_err(ToolError::from);
            let _ = tx.send(r);
        });
        match rx.recv_timeout(Duration::from_millis(1500)) {
            Ok(r) => r.map(|_| "invoke pattern"),
            Err(_) => Ok("invoke pattern (the app is still handling it)"),
        }
    }
}

/// Opens a menu path such as ["File", "Recent", "Report.txt"] in this window and presses the last item.
pub fn navigate_menu(permits: &Permits, hwnd: isize, path: Vec<String>, expect: Expect, approval: Option<&Approval>) -> Result<Done, ToolError> {
    let permits = permits.clone();
    let approval = approval.copied();
    let approved = approval.is_some();
    uia::call(Duration::from_secs(10), move |u| {
        let pid = wins::pid_of(wins::hwnd(hwnd));
        let raw = snapshot::read_tree(u, hwnd, snapshot::MAX_DEPTH)?;
        if let Some(a) = approval {
            a.holds(&path.join(" > "), &raw)?;
        }
        // Later only what is typed is compared: opening a menu changes the state of its own items.
        let typed = |raw: &[snapshot::Raw]| raw.iter().filter(|r| is_typed(r)).filter_map(|r| filled(std::slice::from_ref(r)).pop()).collect::<Vec<_>>();
        let was = if approved { typed(&raw) } else { vec![] };
        let same = || if !approved || typed(&snapshot::read_tree(u, hwnd, snapshot::MAX_DEPTH)?) == was { Ok(()) } else { Err(ToolError::Denied(CHANGED.into())) };
        let clean = |s: &str| s.replace('&', "").trim().to_lowercase();
        for (i, step) in path.iter().enumerate() {
            let mut hit = None;
            let found = poll(Duration::from_secs(2), || {
                // An open menu is a window of its own, without a title. The app's other windows have the same menus.
                for w in wins::of_process(pid).into_iter().filter(|w| w.hwnd == hwnd || (i > 0 && w.title.is_empty())) {
                    if let Ok(raw) = snapshot::read_tree(u, w.hwnd, snapshot::MAX_DEPTH) {
                        if let Some(r) = raw.into_iter().find(|r| r.control_type == UIA_MenuItemControlTypeId.0 && clean(&r.name) == clean(step)) {
                            let sel = Selector { hwnd: w.hwnd, pid, runtime_id: r.runtime_id, automation_id: r.automation_id, name: r.name, control_type: r.control_type, path: r.path };
                            hit = Some((r.el, sel));
                            return true;
                        }
                    }
                }
                false
            });
            let Some((el, sel)) = hit.filter(|_| found) else {
                return Err(ToolError::NotFound(format!("no menu item \"{step}\"")));
            };
            let last = i + 1 == path.len();
            let can_expand = unsafe { el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) }.is_ok();
            if !last && can_expand {
                run_on(u, &permits, &sel, &el, FoundBy::RuntimeId, Action::Expand(true), approved, &same)?;
            } else {
                let e = if last { expect.clone() } else { Expect::Nothing };
                let done = run_on(u, &permits, &sel, &el, FoundBy::RuntimeId, Action::Invoke(e), approved, &same)?;
                if last {
                    return Ok(Done { observed: format!("{} > {}", path.join(" > "), done.observed), ..done });
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(ToolError::NotFound("empty menu path".into()))
    })
}

/// The control with the keyboard focus, if it belongs to `pid`.
pub fn focused_control(pid: u32) -> Result<(String, &'static str, String), ToolError> {
    uia::call(Duration::from_secs(3), move |u| unsafe {
        let el = u.GetFocusedElement()?;
        if el.CurrentProcessId()? as u32 != pid {
            return Err(ToolError::NotFound("the focus is in another app".into()));
        }
        Ok((el.CurrentName()?.to_string(), snapshot::role(el.CurrentControlType()?.0), el.CurrentAutomationId()?.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_is_read_by_its_own_question() {
        let (window, text, button) = (UIA_WindowControlTypeId.0, UIA_TextControlTypeId.0, 0);
        let all: [(&[usize], i32, &str); 7] = [(&[], window, "Orders"), (&[0], window, "Dialog"), (&[0, 0], text, "Delete it?"), (&[0, 1], button, "OK"), (&[1], text, "Password"), (&[2], window, ""), (&[4], window, "Delete file")];
        assert_eq!(texts_around(&all, &[0, 1]), ["Dialog", "Delete it?"]);
        assert_eq!(texts_around(&all, &[4, 0]), ["Delete file"], "its title says enough");
        assert_eq!(texts_around(&all, &[3]), ["Orders", "Delete it?", "Password"], "a button of the main window");
        assert_eq!(texts_around(&all, &[2, 0]).len(), 3, "a dialog without a title or text: everything around it counts");
    }

    fn t(name: &str, role: &'static str, app: &str) -> Target {
        Target { name: name.into(), role, app: app.into(), ..Default::default() }
    }

    #[test]
    fn consequential_words_are_whole_words_in_three_languages() {
        for w in ["Send", "Delete draft", "Submit", "Envoyer", "Löschen", "SENDEN", "Pay now", "Confirm order"] {
            assert!(consequential_word(w).is_some(), "{w}");
        }
        for w in ["Sender details", "Postcode", "Deleted items", "Payment history", "Apply", "Ordering"] {
            assert!(consequential_word(w).is_none(), "{w}");
        }
        assert_eq!(consequential_word("risk_send"), Some("send"), "automation ids split on _");
    }

    #[test]
    fn risk_depends_on_the_target() {
        assert_eq!(classify(&Kind::Invoke, &t("Apply", "button", "fixture.exe")), Risk::Reversible);
        assert_eq!(classify(&Kind::Invoke, &t("Send", "button", "fixture.exe")), Risk::Consequential);
        assert_eq!(classify(&Kind::Click, &t("Löschen", "button", "x.exe")), Risk::Consequential);
        assert_eq!(classify(&Kind::SetText, &t("Send to", "edit", "x.exe")), Risk::Reversible, "typing into a field named Send to is not sending");
        assert_eq!(classify(&Kind::Read, &t("Delete", "button", "x.exe")), Risk::Read);
        let mut pw = t("Password", "edit", "x.exe");
        pw.password = true;
        assert_eq!(classify(&Kind::SetText, &pw), Risk::NotAllowed);
        assert_eq!(classify(&Kind::Type, &pw), Risk::NotAllowed);
    }

    #[test]
    fn enter_in_a_message_box_is_consequential() {
        assert_eq!(classify(&Kind::Keys("Enter".into()), &t("Type a message", "edit", "ms-teams.exe")), Risk::Consequential);
        assert_eq!(classify(&Kind::Keys("Ctrl+Enter".into()), &t("Message body", "document", "olk.exe")), Risk::Consequential);
        assert_eq!(classify(&Kind::Keys("Enter".into()), &t("Text editor", "document", "notepad.exe")), Risk::Reversible);
        assert_eq!(classify(&Kind::Keys("Tab".into()), &t("Type a message", "edit", "ms-teams.exe")), Risk::Reversible);
        assert_eq!(classify(&Kind::Keys("Enter".into()), &t("Send", "button", "notepad.exe")), Risk::Consequential, "Enter on a Send button");
    }
}
