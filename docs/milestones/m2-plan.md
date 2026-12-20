# Milestone 2 plan: Windows automation foundation

Status: **approved by the owner on 20 December 2026**, with decisions D-030 to D-032. Work is on the `milestone-2` branch. Steps 1 to 9 and 11 are done ([report](m2-report.md)); step 10 waits for the owner's Outlook details. Date: 20 December 2026.

Scope from the [roadmap](roadmap.md#milestone-2-windows-automation-foundation). Design rules from [Windows automation](../architecture/windows-automation.md), [agent and tools](../architecture/agent-and-tools.md), the [security model](../architecture/security-model.md) and the [testing strategy](../testing/strategy.md). This plan says how, in what order, and how each part is proven.

## 1. What Milestone 2 delivers, and what it does not

**Delivers:** the Rust engine that finds, launches, reads and operates Windows apps, with verification on every action:
- app discovery and launch;
- window enumeration;
- a UI Automation worker that cannot freeze EsyPilot;
- pruned snapshots with element ids;
- control tools that read back what they did;
- keyboard and mouse fallbacks guarded by a foreground check;
- OCR for reading;
- file search and recent items.

It also delivers a fixture app to test all of this against, and a read-only feasibility study ("spike") of new Outlook.

**Does not deliver:**
- **No AI, no model calls, no tasks a person can ask for.** The engine is exercised only by the self-test and a developer inspector (section 4). The Home page keeps saying tasks start later.
- **No consequential actions.** The tool runner refuses anything classed R2 (send, submit, delete, overwrite) unless it carries an approval token. The approval card arrives in Milestone 4, so in Milestone 2 no tool can press Send, delete or overwrite anything.
- No Outlook adapter: only the read-only spike that decides how to build it in Milestone 5.
- No app and folder permission screens. The permission checks are built and tested here; the screens come with the agent in Milestone 4.

## 2. Before starting: what the owner needs to give

| # | What | Needed for | Blocks |
|---|---|---|---|
| 1 | **D-016:** which account new Outlook uses (Microsoft 365, Outlook.com, Gmail or IMAP), and whether a test mailbox with test contacts can be set up | The Outlook spike (step 10) | Step 10 only |
| 2 | A session of about 45 minutes with the owner present for the Outlook spike | Step 10 | Step 10 only |
| 3 | OK for the tests to open their own Excel instance and their own File Explorer window on a test folder | Step 9 | Step 9 only |
| 4 | Results of the Milestone 1 [manual checks](../testing/m1-manual-checks.md) (Esc twice with EsyPilot in front, Win+Alt+Space and the Start menu) | Not blocking; wanted before the M2 report | Nothing |

Steps 1 to 8 need nothing from the owner.

## 3. Structure

New code lives in `src-tauri/src/automation/`, beside the existing modules, and does not touch Dodo (D-021, D-022). Dodo and the agent cursor learn about actions only through the events described in [agent and tools §7](../architecture/agent-and-tools.md#7-what-the-cursor-and-dodo-are-told).

| Module | Does | Built from |
|---|---|---|
| `automation/apps.rs` | Installed apps from `shell:AppsFolder` (desktop and Store apps, with their app user model ids) plus `App Paths`; launch with `ShellExecuteExW` or `IApplicationActivationManager` | Shell COM interfaces in the `windows` crate |
| `automation/windows.rs` | Top-level windows via `EnumWindows`: process, image path, cloaked (DWM), minimised, elevated; never through UI Automation's root | EsyType's rule (the UIA root hangs on any unresponsive app) |
| `automation/uia/worker.rs` | One or more MTA worker threads owning `IUIAutomation2`, with connection and transaction timeouts; requests over a channel with a deadline | EsyType `caret.rs` (`SetConnectionTimeout`, `SetTransactionTimeout`) |
| `automation/uia/snapshot.rs` | Cache requests, a pruned tree, element ids (`e12`) and selectors | New |
| `automation/tools/` | The tool trait, the first tool set, typed errors, the risk classifier | [Agent and tools §3–5](../architecture/agent-and-tools.md#3-the-tool-contract) |
| `automation/input.rs` | Unicode `SendInput`, key chords, the foreground guard, mouse fallback that puts the pointer back | EsyType `insert.rs` (foreground check, keyboard input) and the M1 self-test |
| `automation/ocr.rs` | `Windows.Media.Ocr` on a PrintWindow picture of the target window only | Windows OCR, en-GB and en-US present on this PC |
| `automation/files.rs` | Bounded search in permitted folders, Recent items (`.lnk` resolved through `IShellLinkW`), open with the default app | Shell APIs |
| `automation/permits.rs` | App and folder grants (SQLite tables) and their checks; default deny, except the fixture app in tests | D-024 storage pattern |

**Dependencies.** Only more features of the `windows` 0.62 crate EsyPilot already uses: `Win32_UI_Accessibility`, `Win32_System_Com`, `Win32_System_Ole`, `Win32_System_Variant`, `Win32_UI_Shell`, `Win32_UI_Shell_Common`, `Win32_UI_Shell_PropertiesSystem`, `Win32_Security`, `Win32_System_Registry`, `Win32_System_ProcessStatus`, `Media_Ocr`, `Graphics_Imaging`, `Storage_Streams`, `Globalization`, `Foundation`. Tool schemas use `schemars` at a version already in the lockfile and the offline cache (0.8.22, 0.9.0 and 1.2.3 all are). Step 1 confirms the build still runs offline. If anything would need a download, work stops and the owner is asked, with its size.

## 4. How the engine is exercised without a model

- **`esypilot --automation-test <out>`**: the automation suite against the fixture app, in the self-test's scratch data folder and its own app identifier (as in Milestone 1), writing results and timings as JSON. `scripts/measure.ps1` samples CPU and memory around it.
- **`esypilot --inspect <target> <out>`**: read-only. Writes a pruned snapshot of one window, chosen by process id or app id, never by title. It has a **redacted mode**, on by default: control labels (button names, field labels, automation ids, control types, patterns) are kept. Content text (email subjects, senders, cell values, file names) is replaced by its length, for example `[text, 42 chars]`. This is what the Outlook spike uses (step 10).
- Neither is reachable from the main window or Dodo. No page pretends EsyPilot can do tasks.

## 5. Key designs

### UI Automation worker

- Each worker thread calls `CoInitializeEx(MTA)` and creates `CUIAutomation8` as `IUIAutomation2`. The connection timeout is 2 s and the transaction timeout 5 s, adjustable per call.
- Requests carry a deadline. If a worker does not answer by the deadline plus a margin, the caller gets `AppNotResponding`. The stuck thread is marked lost and a fresh worker replaces it: a thread blocked inside COM cannot be killed safely, so it is left to finish or die with the process. Lost workers are counted in diagnostics; a cap of four stops runaway thread growth.
- EsyPilot's own windows are excluded by process id. The main thread and the window threads never call UI Automation.

### Snapshots and element ids

- One cache request per snapshot fetches: name, control type, automation id, class, bounding rectangle, enabled, offscreen, has keyboard focus, is password, runtime id, and the available patterns (Invoke, Value, Toggle, SelectionItem, ExpandCollapse, Text, Scroll).
- Pruning: interactive controls, their labels and the containers that give them context. Depth limit 25 and node limit 400 by default, and both are reported when hit. Text is cut to 200 characters. Password fields appear only as "password field", with no value ever read.
- WebView2 and Chromium trees build only on first query, so an empty or tiny tree is retried for up to 1.5 s (EsyType).
- Ids (`e1`, `e2`, …) are per task. Each maps to a selector: window (process and handle), then automation id, then name and control type, then index path, plus the runtime id. Before acting, the element is found again by runtime id, falling back to the selector. If that finds zero elements or more than one, the result is `Stale` and nothing is touched.

### Tools and verification

The first tool set from [agent and tools §4](../architecture/agent-and-tools.md#4-first-tool-set), minus Outlook and the agent tools:

| Group | Tools | Verified by |
|---|---|---|
| Apps | `find_application`, `list_installed_applications`, `find_running_applications`, `launch_application`, `focus_window` | A main window for that app id or process appears and is in front |
| Windows | `find_window`, `inspect_window`, `get_focused_control`, `read_text` | Read only |
| Controls | `focus_control`, `set_text`, `invoke_control`, `toggle_control`, `select_item`, `expand_collapse`, `navigate_menu` | Read back: value, toggle state, selection, expanded state; for invoke, an expected change given by the caller (window opened or closed, element appeared or gone, value changed), otherwise "done, not verified" |
| Input | `type_text`, `press_keys`, `click_at` | Foreground re-checked before every key or click; text read back where the target exposes it |
| Files | `search_files`, `recent_files`, `open_file` | File exists in a permitted folder; the opened window appears |

Copy, move and rename wait until folder grants have screens (Milestone 4), because overwriting and moving outside permitted folders are R2.

- **Typed errors:** `NotFound`, `Stale`, `Disabled`, `Timeout`, `AppNotResponding`, `Denied`, `Elevated`, `Unverified`, `ForegroundChanged`, `PasswordField`.
- **Risk:** each call is classified on the concrete target, using the base risk, consequential words in the control's name, automation id and help text (send, submit, delete, remove, pay, buy, order, publish, post, confirm, sign), and context rules such as Enter in a message box. Anything R2 is refused without an approval token, and none exist in Milestone 2. The classifier is a pure function with its own unit tests, including the fixture's Send and Delete buttons.
- **Never:** typing into or reading password fields; anything in an elevated window (`Elevated`, with a plain reason, no attempt to get round it); the clipboard; a command line or script.
- **Every action** emits `ActionStarted { rect, kind }` and `ActionFinished { outcome, verified }`. The agent cursor shows them, which makes the self-test visible on screen.

### Keyboard and mouse fallbacks

- Text goes in as Unicode `SendInput` (`KEYEVENTF_UNICODE`), in chunks. Before each chunk, the foreground window must still be the expected handle and process, otherwise `ForegroundChanged` and the step stops (EsyType). Modifier keys still held by the person are waited out first (EsyType `wait_for_modifiers_released`).
- A mouse click moves the real pointer, because Windows has no reliable alternative. The step log says so, and the pointer goes back to where it was. It is the only place EsyPilot moves the Windows pointer.
- The person's own input is told apart by the injected flag in the existing keyboard hook, plus a mouse hook. In Milestone 2 it only pauses the running test; pause and resume for tasks come with the agent.
- Known limit from D-027: synthetic keys sent while an EsyPilot window is in front reached no hook on this PC. Fallbacks only type into other apps' windows, so this does not affect them. It is noted in case the spike sees something related.

### OCR

- The target window only, printed by itself (PrintWindow, as in the Milestone 1 pictures), so nothing else on screen is read. OCR runs on the person's PC, with no download and no network.
- It returns words and lines with rectangles. In Milestone 2 OCR is for reading. A click at an OCR'd position is allowed only through `click_at`, marked "found by OCR, less certain".
- Screen reading asks the person once per task (security model §5). With no agent yet, only the tests and the inspector use it.

## 6. The fixture app

`scripts/fixture/fixture.ps1`: a WinForms window built by PowerShell, as EsyType's `bench/e2e/target-window.ps1` does, so no new SDK is needed. Each instance has a unique title and reports its process id, and the tests find it only by that process id. It contains:
- text boxes, including a multi-line one and one that is read-only;
- buttons: plain, disabled, and one that opens a dialog;
- a check box, radio buttons, a list box, a combo box, a menu with a submenu, a tree view and a tab control;
- a password box, which must never be read or typed into;
- buttons labelled Send, Delete and Submit, plus a few of the same words in French and German, for the risk classifier;
- a "slow" mode, where a button blocks the window's thread for 30 s, for the hang test;
- a button that removes and recreates controls, for the stale-element test.

The suite starts its own fixture instances, drives only those, and closes only processes it started. If focus leaves the fixture, it stops itself instead of typing elsewhere (testing strategy §2).

## 7. Order of work

Each step ends with its tests passing before the next starts.

| Step | Work | Proven by |
|---|---|---|
| 1 | Feature flags, empty `automation` module, fixture app, `--automation-test` skeleton; offline build check | Offline release build; fixture starts and closes by process id |
| 2 | Window enumeration, cloaked and elevated detection | Fixture found by process id; hidden windows skipped; EsyPilot's own windows excluded |
| 3 | App discovery and launch | List matches `shell:AppsFolder` count (170 on this PC); the tests launch Calculator (a Store app) by app id and close that window only. If Calculator is already open, the test skips rather than touch it |
| 4 | UIA worker with timeouts and replacement | Hang test: the fixture in slow mode gives `AppNotResponding` within the deadline; the main window keeps answering throughout (a heartbeat measured every 100 ms); a fresh worker serves the next call |
| 5 | Snapshots, pruning, ids, selectors, stale detection | Snapshot of the fixture: every control present with the right type and patterns; password value never present; stale test passes; timings recorded |
| 6 | Control tools with read-back, risk classifier, approval-token gate | Every tool passes on the fixture; Send, Delete and Submit refused as R2 (including other languages); unit tests for the classifier |
| 7 | Keyboard and mouse fallbacks, foreground guard, person's-input detection | Text typed into the fixture reads back exactly, including Unicode (é, ü, emoji); the guard stops typing when another window is put in front (the test's own second window); the pointer returns to where it was |
| 8 | OCR and files | OCR reads the fixture's known text; file search finds files the test created in a scratch folder; Recent items listed |
| 9 | Real apps, read-only (owner's OK, item 3) | Explorer: the test opens its own window on a scratch folder, snapshots it and closes only that window. Excel: the test starts its own instance with a blank workbook, snapshots it and quits only that instance |
| 10 | **Outlook spike** (owner present, items 1 and 2) | The spike report (section 8) |
| 11 | Measurements, Milestone 1 self-test re-run, report | All Milestone 1 checks still pass; numbers in the M2 report |

## 8. The Outlook spike

Read-only, with the owner present, on new Outlook (`Microsoft.OutlookForWindows` 1.2026.1103.200 on this PC).

1. The owner opens Outlook and chooses what is on screen: ideally the test mailbox, otherwise a folder they are comfortable with.
2. `esypilot --inspect` takes redacted snapshots of the main window, timing the first query (WebView2 builds its tree on demand).
3. **The owner** clicks New mail; EsyPilot does not. This creates a draft, which the owner can discard. The inspector snapshots the compose window.
4. The owner types a few letters of a test contact into To. The inspector snapshots the suggestion list, keeping only the list's structure plus the suggestion entries for test contacts.
5. The owner discards the draft. EsyPilot pressed nothing at any point.

The five questions from the [Outlook architecture §5](../architecture/outlook-acceptance-test.md#5-questions-the-spike-must-answer-milestone-2):
1. Are To, Subject, body and Send exposed with stable names or automation ids?
2. Does the suggestion list expose names and addresses as list items?
3. Does the body editor expose its text for read-back?
4. How long is a cold start until "New mail" can be used?
5. Do element names depend on the display language?

Question 5 can only be partly answered on this PC: whether automation ids exist where names would change. Snapshots stay in `D:\AI Projects\Tools\esypilot\runs\outlook-spike\` and never go into the repository. The spike report in the repository holds structure findings only and ends with **go**, **go with Graph** or **rethink**.

## 9. Exit criteria

From the roadmap, with numbers:
- Every tool passes against the fixture app, including the hang, stale, Unicode, foreground-change and password cases.
- Read-only inspection works on Explorer, Excel and new Outlook.
- A hung app produces `AppNotResponding` within its deadline, and EsyPilot's own windows keep answering, with the largest heartbeat gap recorded.
- The Outlook spike report says go, go with Graph, or rethink.
- R2 actions are refused without an approval token, shown by test.
- All Milestone 1 self-test checks still pass, and idle CPU and memory are measured again. Targets: idle CPU unchanged; the UIA worker adds no more than 15 MB private working set at idle; a fixture snapshot takes under 300 ms and an Explorer snapshot under 1 s, median and range reported.

## 10. Risks

| Risk | Effect | Plan |
|---|---|---|
| New Outlook's tree is huge or unlabelled | Slow snapshots, fragile selectors | Node budgets; the spike decides; Graph is the fallback (needs a Microsoft 365 or Outlook.com account, D-016) |
| A UIA call ignores its timeouts in some providers | A worker thread stuck for good | Worker replacement with a cap; tested with the slow fixture |
| Chromium and WebView2 trees appear late | Empty first snapshot | Retry window, measured |
| Store apps launch under a different process | Wrong window chosen | Match by app user model id, not process |
| Elevated windows | Cannot be read or driven | Detect and report `Elevated`; never ask for admin rights |
| Mixed DPI | Click rectangles off | Per-monitor-aware coordinates in physical pixels; this PC has one screen, so it stays an open item |
| Security software flags synthetic input | Input blocked or warnings | Watch for it in step 7; record it; no attempt to evade |
| Offline build gaps | A needed crate missing from the cache | Checked in step 1; ask the owner before any download |
| Classifier misses a consequential control | An unsafe click later | R2 needs approval, and nothing in M2 can approve; more cases added as apps are met; defence in depth, not a guarantee |

## 11. Decisions this plan asks for

- **D-030 (accepted):** the engine is reachable only from the self-test and the developer inspector in Milestone 2, with no user-facing task entry until the agent exists.
- **D-031 (accepted):** the inspector redacts content text by default. Snapshots of real apps stay out of the repository.
- **D-032 (accepted):** copy, move and rename wait for folder-grant screens (Milestone 4). Milestone 2 file tools are read and open only.
- **Owner, still open: D-016** (Outlook account and test mailbox).
