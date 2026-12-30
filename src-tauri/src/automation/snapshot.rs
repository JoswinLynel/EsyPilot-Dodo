//! Pruned snapshots of one window (Milestone 2 plan, section 5): one cache request fetches the whole subtree in a single
//! cross-process call; the result keeps interactive controls, their labels and the containers that give them context,
//! with short element ids (`e1`, `e2`, ...). Password fields appear only as "password field": their value is never read.
use super::error::ToolError;
use super::windows as wins;
use serde::Serialize;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VariantClear, VT_ARRAY, VT_I4};
use windows::Win32::UI::Accessibility::*;

pub const MAX_DEPTH: usize = 25;
pub const MAX_NODES: usize = 400;
/// Empty cells of a table do not count towards `MAX_NODES`, up to this many elements in all: a sheet is mostly empty.
const MAX_WITH_CELLS: usize = 2000;
pub const MAX_TEXT: usize = 200;

#[derive(Serialize, Clone, Debug)]
pub struct Node {
    pub id: String,
    pub depth: usize,
    pub role: &'static str,
    pub name: String,
    pub automation_id: String,
    pub class: String,
    /// left, top, right, bottom in physical pixels.
    pub rect: [i32; 4],
    pub enabled: bool,
    pub offscreen: bool,
    pub focused: bool,
    pub password: bool,
    pub patterns: Vec<&'static str>,
    /// The control's value, cut to `MAX_TEXT`. Never read for password fields.
    pub value: Option<String>,
    /// "on", "off", "partly on", "selected" or "not selected", for controls that have such a state.
    pub state: Option<&'static str>,
}

/// How an element is found again: runtime id first, then automation id, then name and type, then index path.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Selector {
    pub hwnd: isize,
    pub pid: u32,
    pub runtime_id: Vec<i32>,
    pub automation_id: String,
    pub name: String,
    pub control_type: i32,
    pub path: Vec<usize>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Snapshot {
    pub hwnd: isize,
    pub pid: u32,
    pub nodes: Vec<Node>,
    #[serde(skip)]
    pub selectors: Vec<Selector>,
    /// Elements UI Automation returned before pruning.
    pub seen: usize,
    /// True when the depth or node limit cut the snapshot short.
    pub truncated: bool,
    pub ms: u128,
}

impl Snapshot {
    pub fn by_automation_id(&self, aid: &str) -> Option<(&Node, &Selector)> {
        let i = self.nodes.iter().position(|n| n.automation_id == aid)?;
        Some((&self.nodes[i], &self.selectors[i]))
    }
}

pub fn role(t: i32) -> &'static str {
    const NAMES: [&str; 41] = [
        "button", "calendar", "check box", "combo box", "edit", "hyperlink", "image", "list item", "list", "menu", "menu bar",
        "menu item", "progress bar", "radio button", "scroll bar", "slider", "spinner", "status bar", "tab", "tab item", "text",
        "tool bar", "tool tip", "tree", "tree item", "custom", "group", "thumb", "data grid", "data item", "document",
        "split button", "window", "pane", "header", "header item", "table", "title bar", "separator", "semantic zoom", "app bar",
    ];
    t.checked_sub(50000).and_then(|i| NAMES.get(i as usize)).copied().unwrap_or("unknown")
}

const PATTERNS: [(UIA_PATTERN_ID, &str); 7] = [
    (UIA_InvokePatternId, "invoke"),
    (UIA_ValuePatternId, "value"),
    (UIA_TogglePatternId, "toggle"),
    (UIA_SelectionItemPatternId, "select"),
    (UIA_ExpandCollapsePatternId, "expand"),
    (UIA_TextPatternId, "text"),
    (UIA_ScrollPatternId, "scroll"),
];

fn interactive(t: i32) -> bool {
    [
        UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId, UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
        UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId, UIA_SliderControlTypeId, UIA_SpinnerControlTypeId,
        UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId, UIA_DocumentControlTypeId, UIA_SplitButtonControlTypeId, UIA_DataItemControlTypeId,
    ].iter().any(|c| c.0 == t)
}

/// Containers worth showing for context when something inside them is kept.
fn context(t: i32) -> bool {
    [
        UIA_WindowControlTypeId, UIA_MenuControlTypeId, UIA_MenuBarControlTypeId, UIA_ListControlTypeId, UIA_TreeControlTypeId,
        UIA_TabControlTypeId, UIA_TableControlTypeId, UIA_ToolBarControlTypeId, UIA_DataGridControlTypeId,
    ].iter().any(|c| c.0 == t)
}

/// Window chrome that only adds noise: the title bar and scroll bars.
fn noise(t: i32) -> bool {
    [UIA_TitleBarControlTypeId, UIA_ScrollBarControlTypeId, UIA_ThumbControlTypeId].iter().any(|c| c.0 == t)
}

fn cut(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT { s.to_string() } else { s.chars().take(MAX_TEXT).collect::<String>() + "…" }
}

/// The runtime id from an element's cache (a SAFEARRAY of ints inside a VARIANT).
unsafe fn cached_runtime_id(uia: &IUIAutomation2, e: &IUIAutomationElement) -> Vec<i32> {
    let Ok(mut v) = (unsafe { e.GetCachedPropertyValue(UIA_RuntimeIdPropertyId) }) else { return Vec::new() };
    let mut out = Vec::new();
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt.0 == VT_ARRAY.0 | VT_I4.0 && !inner.Anonymous.parray.is_null() {
            let mut p: *mut i32 = std::ptr::null_mut();
            if let Ok(n) = uia.IntSafeArrayToNativeArray(inner.Anonymous.parray, &mut p) {
                if !p.is_null() {
                    out = std::slice::from_raw_parts(p, n as usize).to_vec();
                    CoTaskMemFree(Some(p as _));
                }
            }
        }
        let _ = VariantClear(&mut v);
    }
    out
}

/// Whether a control read with `read_tree` is ticked or selected; None if it has no such state.
pub fn state(el: &IUIAutomationElement) -> Option<&'static str> {
    let has = |p| unsafe { el.GetCachedPattern(p) }.is_ok_and(|u| !u.as_raw().is_null());
    let value = |p| unsafe { el.GetCachedPropertyValue(p) }.ok();
    if has(UIA_TogglePatternId) {
        let on = i32::try_from(&value(UIA_ToggleToggleStatePropertyId)?).ok()?;
        return Some(if on == ToggleState_On.0 { "on" } else if on == ToggleState_Off.0 { "off" } else { "partly on" });
    }
    if has(UIA_SelectionItemPatternId) {
        let on = bool::try_from(&value(UIA_SelectionItemIsSelectedPropertyId)?).ok()?;
        return Some(if on { "selected" } else { "not selected" });
    }
    None
}

fn request(uia: &IUIAutomation2) -> windows::core::Result<IUIAutomationCacheRequest> {
    unsafe {
        let req = uia.CreateCacheRequest()?;
        for p in [
            UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_HasKeyboardFocusPropertyId, UIA_IsPasswordPropertyId, UIA_RuntimeIdPropertyId,
            UIA_ToggleToggleStatePropertyId, UIA_SelectionItemIsSelectedPropertyId,
        ] {
            req.AddProperty(p)?;
        }
        for (p, _) in PATTERNS {
            req.AddPattern(p)?;
        }
        req.SetTreeScope(TreeScope_Subtree)?;
        req.SetTreeFilter(&uia.ControlViewCondition()?)?;
        Ok(req)
    }
}

/// One element of the cached tree, with its COM object (usable only on the worker thread that read it).
pub struct Raw {
    pub el: IUIAutomationElement,
    pub control_type: i32,
    pub name: String,
    pub automation_id: String,
    pub runtime_id: Vec<i32>,
    pub path: Vec<usize>,
    pub depth: usize,
}

/// Every element under the window, depth first, read from one cache request.
pub fn read_tree(uia: &IUIAutomation2, hwnd: isize, max_depth: usize) -> Result<Vec<Raw>, ToolError> {
    let h = wins::hwnd(hwnd);
    if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)) }.as_bool() {
        return Err(ToolError::Stale("the window has closed".into()));
    }
    if wins::process_info(wins::pid_of(h)).1 {
        return Err(ToolError::Elevated("this window runs with administrator rights, so EsyPilot can neither read nor drive it".into()));
    }
    let req = request(uia)?;
    let root = unsafe { uia.ElementFromHandle(h)?.BuildUpdatedCache(&req)? };
    let mut out = Vec::new();
    let mut stack = vec![(root, Vec::<usize>::new())];
    while let Some((el, path)) = stack.pop() {
        let control_type = unsafe { el.CachedControlType() }.map(|c| c.0).unwrap_or(0);
        if noise(control_type) {
            continue;
        }
        let depth = path.len();
        if depth < max_depth {
            if let Ok(kids) = unsafe { el.GetCachedChildren() } {
                let n = unsafe { kids.Length() }.unwrap_or(0);
                for i in (0..n).rev() {
                    if let Ok(k) = unsafe { kids.GetElement(i) } {
                        let mut p = path.clone();
                        p.push(i as usize);
                        stack.push((k, p));
                    }
                }
            }
        }
        let name = unsafe { el.CachedName() }.map(|b| b.to_string()).unwrap_or_default();
        let automation_id = unsafe { el.CachedAutomationId() }.map(|b| b.to_string()).unwrap_or_default();
        let runtime_id = unsafe { cached_runtime_id(uia, &el) };
        out.push(Raw { el, control_type, name, automation_id, runtime_id, path, depth });
    }
    Ok(out)
}

fn keep_flags(raw: &[Raw]) -> Vec<bool> {
    // An element is kept when it is interactive or a named label; a context container when anything under it is kept.
    let mut keep: Vec<bool> = raw.iter().map(|r| {
        let has_pattern = PATTERNS.iter().take(5).any(|(p, _)| unsafe { r.el.GetCachedPattern(*p) }.is_ok_and(|u| !u.as_raw().is_null()));
        interactive(r.control_type) || has_pattern || (r.control_type == UIA_TextControlTypeId.0 && !r.name.trim().is_empty())
    }).collect();
    // Depth-first order: walking back, each earlier element with a smaller depth is the next ancestor.
    for i in (0..raw.len()).rev() {
        if !keep[i] {
            continue;
        }
        let mut d = raw[i].depth;
        for j in (0..i).rev() {
            if d == 0 {
                break;
            }
            if raw[j].depth < d {
                d = raw[j].depth;
                if context(raw[j].control_type) || d == 0 {
                    keep[j] = true;
                }
            }
        }
    }
    keep
}

/// Takes a pruned snapshot of one window. Must run on a UI Automation worker.
pub fn take(uia: &IUIAutomation2, hwnd: isize) -> Result<Snapshot, ToolError> {
    let t = Instant::now();
    let pid = wins::pid_of(wins::hwnd(hwnd));
    // WebView2 and Chromium build their trees only after the first query (EsyType): retry a near-empty tree briefly.
    let mut raw = read_tree(uia, hwnd, MAX_DEPTH)?;
    while raw.len() < 3 && t.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(150));
        raw = read_tree(uia, hwnd, MAX_DEPTH)?;
    }
    let keep = keep_flags(&raw);
    let mut nodes = Vec::new();
    let mut selectors = Vec::new();
    let mut cells = 0;
    let mut truncated = raw.iter().any(|r| r.depth >= MAX_DEPTH);
    for (r, k) in raw.iter().zip(keep) {
        if !k {
            continue;
        }
        if nodes.len() - cells >= MAX_NODES || nodes.len() >= MAX_WITH_CELLS {
            truncated = true;
            break;
        }
        let el = &r.el;
        let password = unsafe { el.CachedIsPassword() }.is_ok_and(|b| b.as_bool());
        let patterns: Vec<&'static str> = PATTERNS.iter().filter(|(p, _)| unsafe { el.GetCachedPattern(*p) }.is_ok_and(|u| !u.as_raw().is_null())).map(|(_, n)| *n).collect();
        let value = if password || !patterns.contains(&"value") {
            None
        } else {
            unsafe { el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }.ok()
                .and_then(|v| unsafe { v.CurrentValue() }.ok()).map(|b| cut(&b.to_string()))
        };
        cells += (r.control_type == UIA_DataItemControlTypeId.0 && value.as_ref().is_none_or(String::is_empty)) as usize;
        let rc = unsafe { el.CachedBoundingRectangle() }.unwrap_or_default();
        let id = format!("e{}", nodes.len() + 1);
        nodes.push(Node {
            id,
            depth: r.depth,
            role: role(r.control_type),
            name: if password && r.name.is_empty() { "password field".into() } else { cut(&r.name) },
            automation_id: r.automation_id.clone(),
            class: unsafe { el.CachedClassName() }.map(|b| b.to_string()).unwrap_or_default(),
            rect: [rc.left, rc.top, rc.right, rc.bottom],
            enabled: unsafe { el.CachedIsEnabled() }.is_ok_and(|b| b.as_bool()),
            offscreen: unsafe { el.CachedIsOffscreen() }.is_ok_and(|b| b.as_bool()),
            focused: unsafe { el.CachedHasKeyboardFocus() }.is_ok_and(|b| b.as_bool()),
            password,
            patterns,
            value,
            state: state(el),
        });
        selectors.push(Selector {
            hwnd, pid, runtime_id: r.runtime_id.clone(), automation_id: r.automation_id.clone(), name: r.name.clone(), control_type: r.control_type, path: r.path.clone(),
        });
    }
    Ok(Snapshot { hwnd, pid, nodes, selectors, seen: raw.len(), truncated, ms: t.elapsed().as_millis() })
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum FoundBy {
    RuntimeId,
    Selector,
}

/// Finds an element again before acting on it: by runtime id, else by its selector if exactly one element matches.
/// Zero or several matches is `Stale`, and nothing is touched.
pub fn find_again(uia: &IUIAutomation2, sel: &Selector) -> Result<(IUIAutomationElement, FoundBy), ToolError> {
    find_in(&read_tree(uia, sel.hwnd, MAX_DEPTH)?, sel)
}

pub fn find_in(raw: &[Raw], sel: &Selector) -> Result<(IUIAutomationElement, FoundBy), ToolError> {
    if !sel.runtime_id.is_empty() {
        if let Some(r) = raw.iter().find(|r| r.runtime_id == sel.runtime_id) {
            return Ok((r.el.clone(), FoundBy::RuntimeId));
        }
    }
    let hits: Vec<&Raw> = raw.iter().filter(|r| r.control_type == sel.control_type && if !sel.automation_id.is_empty() {
        r.automation_id == sel.automation_id
    } else if !sel.name.is_empty() {
        r.name == sel.name
    } else {
        r.path == sel.path
    }).collect();
    match hits.as_slice() {
        [one] => Ok((one.el.clone(), FoundBy::Selector)),
        [] => Err(ToolError::Stale(format!("the {} \"{}\" is no longer there", role(sel.control_type), if sel.name.is_empty() { &sel.automation_id } else { &sel.name }))),
        many => Err(ToolError::Stale(format!("{} elements now match the {} \"{}\"; not guessing which", many.len(), role(sel.control_type), sel.name))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_and_cut() {
        assert_eq!(role(50000), "button");
        assert_eq!(role(50040), "app bar");
        assert_eq!(role(1), "unknown");
        assert_eq!(cut(&"é".repeat(250)).chars().count(), MAX_TEXT + 1);
        assert_eq!(cut("short"), "short");
    }
}
