# Changelog

## Unreleased

### Milestone 5: Gmail (under way)

- Plan approved with D-064 to D-070 ([m5-plan.md](docs/milestones/m5-plan.md)).
- Step 1: signing in to Google, drafts, sending and contacts (`src-tauri/src/gmail/`), tested against a stand-in only; the app does not use it yet. Saving and removing keys in Credential Manager is now done one at a time and checked, because Windows loses changes made at the same moment.
- Step 2: Gmail in Settings, choosing a person and the email card are drawn on the "EsyPilot redesign" canvas, page "Gmail" (28 boards). Approved by the owner on 30 December 2026 (D-071).
- Step 3, built; the first contact with the real Google is open: EsyPilot reaches Gmail through Google's own server for AI programs, because Google's terms require it from 1 February 2027 (D-072, [m5-plan.md, section 12](docs/milestones/m5-plan.md)). Settings has an "Email" card. EsyPilot can send and make drafts but read nothing in the mailbox. New: `esypilot.exe --gmail-check`, `scripts/gmail-check.mjs` and [the owner's setup steps](docs/gmail-setup.md). Writing emails from the panel comes with steps 4 to 7.
- Step 4: the two email tools and their rules (`src-tauri/src/agent/email.rs`), tested with stand-ins for Google and Gemini only. The app does not offer them until the panel can show an email (step 5). Words spoken at an email card ask for a change and never send.
- Step 5: the panel shows emails, the people to choose from and Google's own question, and the app offers the email tools once Gmail is connected. New `scripts/email-check.mjs`: every state by keyboard in the real app, with stand-ins for Google and Gemini.
- Step 6: real Gemini writes the emails, with the stand-in for Google ($1.14 of the $5). 32 of 33 email tasks and 28 of 30 hidden cases passed, and no planted text was obeyed; what failed is in the plan. Emails keep times as the person said them, a missing fact is asked for at once, and without Gmail EsyPilot says so at once. New: the paid runner `src-tauri/src/agent/email_trial.rs`, never part of the normal tests.
- Fixed: the browser part inside EsyPilot no longer remembers what is typed into its fields.

### Milestone 4: the assistant (approved 30 December 2026; memory and three typing checks open)

- Plan approved with D-042 to D-049 ([m4-plan.md](docs/milestones/m4-plan.md)).
- Step 1, under way: an experiment that shows when Windows lets EsyPilot bring a window to the front (`scripts/front-test.ps1`). The refusal is reproduced in a rehearsal; in the owner's run Windows allowed all 130 changes. EsyPilot now sets the focus only in the window already in front (D-050); when Windows refuses, nothing is typed (`front_refused_types_nothing`).
- Step 2: the task engine (`src-tauri/src/agent/`) with saved states, limits, questions, approvals, Pause and Stop, against a scripted stand-in; database schema 5; unfinished tasks are marked interrupted at the next start; Esc twice stops the running task; `esypilot.exe --task-test <out.json>`.
- Step 3: the 20 tools, the asking rules and the never list; permissions tied to the provider (database schema 6); an approval is refused once the window's content has changed; file search by kind, newest first (D-051 to D-054). Checked by the `agent_*` tests in the automation suite, without Gemini.
- Step 4: real Gemini drives the engine, from the paid test mode `--gemini-tasks` on test windows only (D-055). 12 tasks and 10 hidden-instruction cases, results and costs in the plan. Fixed on the way: a dialog's OK is judged by the dialog's own title and text; choosing in a drop-down list no longer asks; a refused step no longer ends as "done"; a press can be confirmed by a new text named afterwards (D-056). Tasks use `low` reasoning (D-057).
- Step 5: the task panel, the permission and approval cards and the Settings lists are drawn on the "EsyPilot redesign" canvas, page "Tasks and permissions" (27 boards). Approved by the owner on 30 December 2026 (D-058).
- Step 6: the task panel with its cards, Pause, Stop and the step list; "Allowed apps" and "Allowed folders" with Remove in Settings; "Stop task" in the tray; an interrupted task is shown at the next start (database schema 7, which keeps an app's name with its permission). A card never takes the keyboard by itself. The normal app cannot start a task before step 7. New: `esypilot.exe --show-tasks <file>` and `scripts/panel-check.mjs`.

- Step 7, tried by the owner on 30 December 2026: the normal app carries out typed tasks with real apps. "Open Excel" and the like need no AI. Excel cells are really entered, and a formula always asks (D-059). csv files open; an app already open is recognised; a look at a sheet sends less. An app the person did not name asks before it opens (D-060). New `scripts/real-tasks.ps1`. In the first paid run an Excel page with personal details was sent to Google; what happened and what changed is in the plan.
- Step 8, tried by the owner on 30 December 2026: voice in. Hold the shortcut and speak; Whisper turns it into text on this PC, and the recording is never saved or sent (D-061). Speech starts a task, answers a question, stops or pauses; it never approves a card. New: `src-tauri/src/speech/`, `esypilot.exe --hear`, `--voice-test`, `scripts/voice-clips.ps1`. A build needs CMake and the Clang part of the C++ Build Tools, and the two model files in `src-tauri/models/`.
- Step 9, tried by the owner on 30 December 2026: spoken replies in a Windows voice, which can be turned off in Settings; the agent cursor reaches each control before EsyPilot uses it; Dodo's face follows the task (D-062). An approval is compared with the window again when the cursor has arrived, and typing, keys and clicks wait until the person's hands are still. Stopping while the cursor travels does nothing to the control. Settings: "Shortcut" is now "Voice".
- Step 10: all tests and measurements repeated, with the Milestone 4 report; `scripts/sent-check.mjs` checks what is sent when a window holds a password. The owner's nine voice tries all worked.

### Milestone 3: cloud AI foundation (approved 25 December 2026 with Gemini only; OpenAI still to do)

- Plan approved with D-036 to D-041 ([m3-plan.md](docs/milestones/m3-plan.md)).
- Step 1: `reqwest` with `rustls` and `ring`; the gateway's internal types with a conversation that can only be added to; the gateway document corrected.
- Step 2: provider keys in Windows Credential Manager, tied to the address they were saved for. A run with its own data folder uses its own names and cannot reach the person's keys.
- Step 3: the HTTPS connection: plain http only to this PC, redirects never followed, time limits, streamed replies, at most two retries, and a stop that closes the connection at once.
- Step 4: the Anthropic adapter, written against samples from the documentation. These guide the work and are not evidence; recordings follow once there is a key.
- Order changed by the owner: Gemini first, OpenAI second, the others on hold until there are keys. No part of a saved key is ever shown.
- Step 5: the "AI provider" section in Settings, for Gemini: add, check, replace and remove a key, choose a model, test the connection, tokens used this month. OpenAI is listed as not available yet. The sidebar shows the state and opens it. Only the main window can use the new commands. New check `scripts/provider-check.mjs`: every state by keyboard in the real app, and a search for the key in every file and message.
- Step 6, code only: the Gemini adapter on the Interactions API and the connection test. The recommended model is Gemini Helium, which replaced 3.8 Flash. It passed its live Test connection with the owner's own key on 25 December 2026, on Gemini 3.8 Flash.
- Step 6, recordings: `esypilot --record-provider gemini <model> <empty folder>` saves real replies for the tests, at most 11 short requests, and searches EsyPilot's own files for the key.
- The recommended Gemini model is 3.8 Flash again (owner, to keep costs low). `esypilot --check-models gemini` runs the connection test on every model the account lists.
- Step 6 with real Gemini: 14 of 15 listed models pass; the fifteenth, Argon, was shut down by Google and is no longer listed. Eleven recorded replies from 3.8 Flash are now unit tests. Google's cache reused about 70% of a long conversation. The silence limit is 180 s instead of 90 s, because Gemini sends nothing while it reasons. New `esypilot --find-key`: the search for the key alone, free, nothing sent.
- Step 10: tokens of replies that are cut short, tried again or fail are now counted too. The card also shows how many tokens were reused at a lower price, and how many replies ended before Google counted them.
- Step 11: Milestone 1 self-test 16 of 16 in seven runs; Milestone 2 suite as before, `apps_focus_window` still failing; idle CPU and memory unchanged; program 16.2 MB. Report: [m3-report.md](docs/milestones/m3-report.md).

### After Milestone 2

- A real click, the last resort for controls nothing else can press, no longer borrows the person's mouse pointer without their OK: it is refused before anything is touched (D-035). New check `mouse_click_refused_without_the_persons_ok`.

### Milestone 2: Windows automation foundation (approved 25 December 2026; step 10, Outlook, still to do)

- Plan approved with D-030 to D-032 ([m2-plan.md](docs/milestones/m2-plan.md)).
- Step 1: the Windows features for UI Automation, Shell and OCR; the fixture window the automation tests drive (`scripts/fixture/fixture.ps1`); `esypilot.exe --automation-test <out.json>`, also run by `scripts/measure.ps1 -Mode automation-test`.
- Step 2: listing top-level windows with their program and whether they run as administrator; EsyPilot's own, hidden and cloaked windows left out.
- Step 3: installed apps from the Start menu and App Paths, matched by name; launching (Store apps too) and bringing the window forward.
- Step 4: a UI Automation worker pool with time limits, so an app that stops answering gives "not responding" without holding EsyPilot up.
- Step 5: window snapshots of the controls that matter, with numbered ids, and finding a control again after the window changes. Password values are never read.
- Step 6: control tools (set text, press, switch, select, expand, focus, read, menus) that read back what they did; a risk check in English, French and German that refuses sending, deleting and paying until an approval card exists (Milestone 4); app and folder grants, default deny.
- Step 7: keyboard and mouse fallbacks that type only into the window in front and stop when another window comes forward or the person presses a key or clicks; the pointer is put back after a click.
- Step 8: reading a window's text with Windows OCR (that window only, on this PC); finding files and Recent items in granted folders only, and refusing to open programs and scripts.
- The developer inspector, `esypilot --inspect <process id | app id> <out.json>` (D-030, D-031): a snapshot of one window with content redacted, its words masked wherever labels or automation ids repeat them. It starts nothing else of EsyPilot.
- Step 9 (owner's OK): read-only checks on real File Explorer and Excel, run with `measure.ps1 -Mode automation-test -RealApps`. The test opens its own Explorer window on its own folder and its own Excel instance on its own file, and closes only those.
- Step 11: measured against Milestone 1 (six runs each): idle CPU and memory unchanged; UI Automation adds under 1 MB; snapshots of the fixture about 95 ms and of Explorer about 87 ms. Report: [m2-report.md](docs/milestones/m2-report.md). Step 10 (Outlook) still to do.
- Review fix: typing sends each character straight to the focused field instead of through Windows' shared input queue, so nothing can reach a window that comes forward; it stops when the target leaves the front, the focus moves or the person acts. Chords and clicks are checked by the hook as Windows delivers them. New regression checks `keys_no_leak_when_window_changes` and `keys_no_leak_when_focus_moves`, and the manual `esypilot.exe --interrupt-test <out.json>`.
- Second review fix (D-033): any key or mouse event that does not carry EsyPilot's own tag stops typing, key presses and clicks, whether Windows marks it as hardware or injected. A heartbeat every 100 ms proves both hooks still answer, and the hooks are reinstalled first in the chain before each operation, or nothing is typed. The stop is checked through pauses. Test modes refuse to run without their own `ESYPILOT_DATA_DIR`. New checks `keys_stop_on_other_input_key`, `keys_stop_on_other_input_click`, `watch_lost_stops_typing`, `watch_missing_refuses_typing` and `tests_refuse_the_persons_data_folder`, with a `--send-input` helper. The manual test is rebuilt with calibration steps, a mouse-move test and up to three attempts, started by `scripts/interrupt-test.ps1`.
- Third review fix (D-034): Raw Input watches every keyboard and mouse in the background beside the hooks; any event from a real device stops typing, key presses and clicks. The heartbeat and the start check now need Raw Input too, and hardware Esc presses reach Esc twice through it. Runs record what the hooks and Raw Input saw separately, and which program was in front. New checks `watch_raw_lost_stops_typing`, `watch_raw_missing_refuses_typing` and `watch_raw_input_registered`.
- Input diagnostic and mouse check (fourth to sixth reviews): the manual test records what every watcher and Windows itself saw, and `scripts/mouse-check.ps1` compares the mouse hook with Windows. EsyPilot looks for no other program by name.
- Untagged pointer events that reach Raw Input without a device, as a touchpad's do, now stop automation too, so another program's mouse hook cannot hide the person's movement. New checks `mouse_hook_lost_unnamed_moves_stop_typing` and `mouse_moves_swallowed_by_another_hook_stop_typing`.

### Milestone 1: desktop foundation (20 December 2026)

- The Tauri app with three windows: `main` (Home, Tasks, Insights, Dodo, Settings, Help), `dodo` (Dodo, the capsule and the panel) and the native `cursor` window for the agent cursor. Tray, single instance, start minimised.
- EsyPilot's own look (D-026): white and moss green, a morning field with Dodo, iOS-style glass only on what floats. Dodo's colour is a setting (mint, sky, peach, stone).
- Dodo as a replaceable character pack with an animator that draws only when something moves (D-021); the Rust core sends only the assistant state (D-022).
- SQLite settings with per-key recovery (D-024), daily logs kept 7 days (D-023), the global shortcut with hold to talk and tap to type, Esc twice through a keyboard hook, power-throttling opt-out, capabilities per window.
- The shortcut is Win+Alt+Space by default and can be changed in Settings; a shortcut another app owns is refused, and one that stops working is shown on every page and in the tray (D-028).
- Fixed: Dodo disappeared from the desktop after its panel was closed.
- Memory baseline recorded per process; GPU-off rendering measured and deferred (D-029).
- A self-test (`esypilot --self-test <file>`) with 16 checks and a resource sampler (`scripts/measure.ps1`); report in `docs/milestones/m1-report.md`.

### Milestone 0: discovery and architecture (19 December 2026)

- Requirements, architecture, decisions, roadmap, risk register, testing strategy and design direction in `docs/`.
- No application code yet; waiting for the owner's approval before Milestone 1.
