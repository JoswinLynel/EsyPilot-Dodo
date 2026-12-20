# Milestone 2 report: Windows automation foundation

Date: 20 December 2026. Branch `milestone-2`; main stays at Milestone 1. Scope from the [plan](m2-plan.md): the engine that finds windows and apps, reads them through UI Automation, operates controls and checks the result, with keyboard, mouse and OCR fallbacks, a risk gate and grants. **EsyPilot still cannot do tasks**: there is no AI (Milestone 3) and nothing a person can ask for (D-030). Every result below comes from the real engine against real windows, never from mocks. **Step 10 (new Outlook) has not been done**: it waits for the owner's account details, test mailbox and a supervised session, so the exit criteria about Outlook are open.

## Exit criteria

| Criterion (plan, section 9) | Status |
|---|---|
| Every tool passes against the fixture, including hang, stale, Unicode, foreground change and password | Met |
| Read-only inspection works on Explorer, Excel and new Outlook | Explorer and Excel met; Outlook waits for step 10 |
| A hung app gives "not responding" within its deadline and EsyPilot keeps answering | Met (1504 ms for a 1 s deadline plus 500 ms margin; longest gap 0 ms) |
| The Outlook spike report says go, go with Graph, or rethink | Open (step 10) |
| R2 actions refused without an approval token, shown by test | Met |
| Milestone 1 checks still pass; idle CPU and memory measured again against the targets | Met (section 3; the Esc-twice skips in section 2) |

## Review fixes (owner's review, 20 December 2026)

The owner did not approve the milestone with typing able to leak into another window, and asked for real tests of stopping when the person acts. Both are handled below. The rest of this report has been updated to match.

### Input leak: root cause

`SendInput` does not deliver keys to a window. It puts them in Windows' shared input queue, and Windows hands each one later to whichever window is in front at the moment it processes it. EsyPilot checked the window in front before each group of four characters, but keys already in the queue could not be recalled. If another window came forward in between, they went to it.

The automation test now shows this every time it runs. It types the old way through the queue, but only counts what happens instead of stopping anything (`diag_leak_without_gate`). In the four final runs, 1 to 3 key presses sent while the target was in front were delivered after the second window came forward, and 2 to 4 characters reached it.

A first fix checked every key again inside the keyboard hook, at the moment Windows processes it. It held back most keys but not all: in one of ten trials one character still got through, because Windows chooses the receiving window after the hook has run. Any fix that still goes through the shared queue keeps that gap, so it was dropped for typing.

### Input leak: the fix

Typing no longer uses the shared queue. Each character is sent straight to the field that has the keyboard focus, as a character message addressed to that field (`WM_CHAR`, sent and waited for). It cannot arrive anywhere else, whatever happens on screen. Before every character EsyPilot checks three things, and stops at once if any has changed:

- the target window is still the top-level window in front;
- the same field still has the focus;
- the person has not pressed a key or clicked. The keyboard and mouse hooks raise a stop the moment the person's input arrives.

Password protections are kept: a password field is still refused before anything is sent (`keys_refuse_password_and_enter_on_send` passes). A second check now refuses a password-style edit control at the field itself. Typing also refuses to start unless the focused field is the chosen element's own window.

Key chords such as Ctrl+A, and clicks, cannot be sent as messages addressed to one window, so they still use the queue. They now carry a tag, and the hook passes each press only while the target is still in front and no stop has been raised; otherwise it holds the press back. A click is also refused when another window covers the point. See the known limitations.

### Regression tests

- `keys_no_leak_when_window_changes`: while typing 2,000 characters, the test brings its second window forward once at least 20 have arrived. Ten trials per run. The test passes only if all ten stop with "another window came to the front" (or "Windows was switching windows"), the second window received nothing, and the target holds exactly the characters EsyPilot reports as delivered.
- `keys_no_leak_when_focus_moves`: while typing into one field, the test moves the focus to another field of the same window. Three trials per run: typing must stop, and the other field must receive nothing.

Results on the final build, four runs in a row (`m2-fix-9` to `-12`):

- window change: 40 of 40 trials clean, and 0 characters reached the second window;
- focus move: 12 of 12 trials clean;
- each run as a whole: 52 passed, 0 failed, 1 skipped (real apps not requested) and 2 diagnostics.

The Milestone 1 self-test then passed 16 of 16 twice, and the unit tests pass, 24 in all.

Earlier runs while building the fix found two cases where typing stopped without need. In both, no character went anywhere:

- Windows briefly reports no window in front while switching. This now stops with its own message, "Windows was switching windows".
- Windows briefly reports a control inside the target as the window in front. The window in front is now compared by its top-level window.

In every run since typing stopped using the queue, no character has reached another window or field.

### Stopping when the person acts: manual test

The automation test cannot act as a person: Windows marks its input as synthetic, and the hooks ignore synthetic input by design. A separate manual test was therefore built: `esypilot.exe --interrupt-test <result.json>`. It opens its own test window and gives two tests, each started with OK in a message box:

1. EsyPilot types slowly for up to 30 s; the person presses Shift once.
2. The same, but the person clicks once on an empty part of the test window.

Each test passes only if typing stopped for that reason ("you pressed a key", "you clicked"), before the end of the text, and the field holds exactly the characters EsyPilot reports. The time between the person's input and typing noticing it is recorded. A dry run, with both prompts cancelled, ran from start to finish and wrote its result file.

**Result: not yet run by the owner.** It will be added here once it has been.

### Status at a glance

| Fixed | Known limitations | Outstanding manual checks |
|---|---|---|
| Typing leaking into a window that comes forward (above) | Typing works only where the app accepts characters sent straight to its field. The WinForms fixture does; some modern apps do not. Then EsyPilot stops after 8 characters with a clear message and does not fall back to the shared queue. It needs the field's text to be readable to tell. | Key press stops typing (`--interrupt-test`, test 1) |
| Typing continuing when the focus moves to another field | Key chords and clicks still go through the shared queue, checked by the hook. In theory one could still land in a window that came forward in that instant. Not seen, but the typing trial above shows the gap exists. | Click stops typing (`--interrupt-test`, test 2) |
| A fixture read before it had written its ready file (rare test failure, test code only) | Opening a file with its app not run for real; mixed DPI; Recent-list side effects; slight over-redaction (section 5) | Milestone 1: Esc twice with EsyPilot in front; Win+Alt+Space against the Start menu |
| | | Step 10, Outlook (waits for the owner) |

## 1. What was built

| Part | Where | Notes |
|---|---|---|
| Window list | `automation/windows.rs` | Visible, uncloaked top-level windows with program and elevation; EsyPilot's own left out |
| Apps | `automation/apps.rs` | Start menu (Shell AppsFolder) and App Paths; launch, Store apps by app id; brought to the front |
| UI Automation worker pool | `automation/uia.rs` | MTA threads with connection (2 s) and transaction (5 s) timeouts and a deadline guard that replaces a stuck worker (at most 4 lost) |
| Snapshots | `automation/snapshot.rs` | One cached tree read, pruned to what matters (depth 25, 400 nodes), ids `e1…`; finding an element again by runtime id, then by selector; password values never read |
| Control tools | `automation/tools.rs` | Set text, press, switch, select, expand, focus, read, menus, focused control; each one finds its element again, passes the gate and reads back its effect |
| Risk gate and grants | `automation/tools.rs`, `automation/permits.rs`, `storage.rs` migration 2 | R2 words in English, French and German, Enter in messaging apps; an `Approval` that nothing in Milestone 2 can create; app and folder grants, default deny |
| Keyboard and mouse fallbacks | `automation/input.rs`, `keyhook.rs` | Text sent character by character straight to the focused field, checked before each one (review fix); chords and clicks tagged and checked by the hook as Windows delivers them; the person's own keys, clicks and wheel stop it at once (counts only); the pointer put back after a click |
| OCR | `automation/ocr.rs` | Windows.Media.Ocr on a PrintWindow picture of the target window only, doubled when small |
| Files | `automation/files.rs` | Search inside granted folders (bounded, never through junctions), Recent items, open with the default app; programs and scripts refused (D-032) |
| Developer inspector | `automation/inspect.rs` | `esypilot --inspect <process id or app id> <out.json>`; redacted (D-031) |
| Automation test | `automation/suite.rs`, `scripts/fixture/fixture.ps1`, `scripts/m2.sh` | `esypilot --automation-test <file> [--real-apps]`; `measure.ps1 -Mode automation-test [-RealApps]` |

Dependencies: none added. Only more features of the `windows` 0.62 crate already in the offline cache (the plan's list, plus `Win32_Storage_FileSystem` for reading shortcut targets). `schemars` tool schemas wait for the model (Milestone 3), since nothing consumes them yet.

## 2. Tests

The automation test (`measure.ps1 -Mode automation-test -RealApps`) ran three times on the step 11 build: **55 checks passed and 0 failed each time**, plus one diagnostic. After the review fix it has 56 checks and 2 diagnostics. It ran four times without real apps: 52 passed, 0 failed, 1 skipped (real apps) each time. The four real-app checks were not run again, because they type and click nothing. Everything runs on the test's own fixture window unless it says otherwise.

| Area | Checks | Result |
|---|---|---|
| Fixture | Starts, is found by the process id it reports, closes by itself | Pass |
| Windows | The fixture found by process; EsyPilot's own windows left out; a hidden window skipped | Pass (6 windows, 0 elevated) |
| Apps | Start menu count equals the Shell's (170, 62 Store), plus 50 from App Paths; "calculator" found; Calculator launched, in front, closed only when the test started it; windows brought forward | Pass |
| Hung apps | The fixture hangs (Windows agrees); the call gives "not responding" after 1504 ms with a 1 s deadline; a fresh worker answers in 94 ms; UI Automation's own timeout is mapped too; EsyPilot's window answered 93 of 93 pings, slowest 0 ms; lost workers finish | Pass |
| Snapshots | Every expected control (47 of 49 kept); disabled state, "Löschen" and read-only text read; the password never read; ids `e1…e47`; time; found again by runtime id, then by selector after a rebuild; "stale" when removed | Pass |
| Control tools | Set text with read-back (Unicode too); read-only, disabled and password refused; press with an expected change; switch on and off; radio and list selection; expand and collapse; menu File > Recent > Report.txt; focus and focused control; read text; a dialog opened and closed | Pass |
| Risk gate and grants | Send, Delete, Submit, Envoyer, Löschen, Senden refused with no effect; nothing works without the app granted | Pass |
| Keyboard and mouse | Unicode typed and read back; a chord then typing; line breaks; password and Enter on Send refused; typing stops when another window comes forward or the focus moves, and nothing reaches the other window or field (review fix); a click lands and the pointer returns; a click on Delete refused | Pass |
| OCR | Known text read, every line inside the window, the password never; a closed window refused | Pass (about 230 ms) |
| Files | Search inside the granted folder; outside, programs and scripts refused; missing file reported; Recent items read (counts only) | Pass |
| Inspector | Run as its own process: labels kept, the read-only text, title and list entries redacted, nothing of the content in the file; an unknown app id gives "not found" | Pass |
| Real File Explorer (step 9) | Its own window on its own folder: the three test files listed; closed alone, the shell and other Explorer windows untouched | Pass |
| Real Excel (step 9) | Its own instance (`/x /r`) on its own CSV: the ribbon and a cell read; quit by closing its window, other Excel processes untouched | Pass |

Unit tests: 24 pass (`cargo test --offline`), among them the risk classifier in three languages, the redaction, the file search through a junction, the grants and the input gate.

**Milestone 1 self-test.** On the final build it passed 16 of 16 twice in a row. In the twelve measurement runs below (chained in the background, both builds), "Esc twice" was skipped every time, on main as well: during the 960 ms gap another window took the foreground, and the helper then presses nothing rather than press into someone else's window. Its 120 ms half worked each time (1 stop, 4 key events). One run of main also failed "Dodo never takes focus" (8 losses); the same build passed the other five, and no run of Milestone 2 failed it.

## 3. Measurements

Both builds were measured the same way, alternating, six runs each: Milestone 1 from `main` (232735d), built in its own worktree and target folder, and the final Milestone 2 build. Each figure is the median of the six per-run medians, with the range of those medians. All processes of EsyPilot counted, WebView2 included.

| Phase | Build | CPU % of machine | Working set MB | Private MB |
|---|---|---|---|---|
| Idle, main window open | Milestone 1 | 0.63 (0.47 to 0.86) | 550 (540 to 562) | 262 (259 to 288) |
| | Milestone 2 | 0.39 (0.00 to 0.78) | 542 (535 to 564) | 259 (254 to 283) |
| Busy: cursor moving, Dodo listening | Milestone 1 | 3.34 (2.74 to 3.77) | 542 (536 to 564) | 256 (254 to 286) |
| | Milestone 2 | 3.08 (2.71 to 4.21) | 539 (532 to 546) | 254 (252 to 257) |
| Idle after busy | Milestone 1 | 0.35 (0.00 to 0.63) | 545 (538 to 574) | 258 (257 to 289) |
| | Milestone 2 | 0.39 (0.23 to 0.94) | 542 (533 to 549) | 256 (254 to 260) |
| Idle, main window closed | Milestone 1 | 0.00 (0.00 to 0.15) | 427 (415 to 458) | 183 (180 to 214) |
| | Milestone 2 | 0.04 (0.00 to 0.08) | 422 (416 to 432) | 181 (179 to 183) |

Idle CPU and memory are unchanged: the differences are inside the run-to-run spread. The 280 MB seen once after step 1 was that spread (main itself reaches 288). After three runs each, Milestone 2's busy CPU looked higher (4.18 against 3.14); three more runs each showed it was noise.

| Target | Result (three runs) |
|---|---|
| UI Automation adds no more than 15 MB private working set at idle | +0.5, +0.7 and +0.8 MB (EsyPilot's own process, before the first UI Automation call and after one snapshot and 5 s idle) |
| Fixture snapshot under 300 ms | Medians 103, 95 and 92 ms (range 87 to 143) |
| Explorer snapshot under 1 s | Medians 87, 88 and 86 ms (range 82 to 143), 98 elements kept of 124 |
| Excel snapshot (no target) | Medians 212, 208 and 177 ms (range 177 to 294), 351 kept of 382; window shown in 1.3 to 2.3 s |
| EsyPilot keeps answering while an app hangs | 93 of 93 pings answered, longest gap 0 ms |

In normal use none of this memory is spent: the engine is reachable only from the tests and the inspector (D-030), so EsyPilot never loads UI Automation on its own.

## 4. What was found along the way

- **Hung apps.** PowerShell's `Start-Sleep` keeps pumping messages, so the first "hang" was not one; the fixture now blocks its thread. A window's own title is answered by Windows, not by the app, so the hang probe reads the app's controls. UI Automation's own timeout comes back as `0x800705B4`, now mapped to "not responding".
- **Modal dialogs.** Pressing a button that opens a WinForms dialog held the UI Automation call until the dialog closed. Buttons that are real Windows buttons are now pressed with a posted click, others on a helper thread given 1.5 s.
- **Typing could leak into a window that came forward** (fixed after the owner's review, see the review section): keys put in Windows' shared queue go to whichever window is in front when they are delivered. Typing now sends each character straight to the focused field.
- **OCR and small text.** Windows OCR missed text under about 20 px, which is how DPI-unaware apps print at 192 dpi. Doubling the picture fixed it: every expected word, including the disabled button and "Löschen".
- **Redaction needed a second rule.** Real snapshots showed content in labels and ids: Explorer's Refresh button quotes the folder, Excel names automation ids after the file. Every content word is now masked wherever it is repeated. This hides a little too much (a word of the window title, such as "Excel", is masked in labels too), which is the safe side.
- **Explorer hides known extensions**, so file names are matched with or without them.
- **Windows' foreground lock** keeps a launched app's window behind; launching now brings it forward and says so.

## 5. Not verified

- **Stopping when the person presses a key or clicks**: the automation test cannot act as a person (its input is marked synthetic and ignored by design). The manual test `--interrupt-test` is built and waits for the owner (review section).
- **Opening a file with its app** is not run for real: on this PC it would open a file in the owner's Notepad, browser or File Explorer. Its refusals are tested.
- **Real Outlook** (step 10).
- **Mixed DPI**: this PC has one screen.
- **Side effects of the real-app checks**: Excel and Explorer may add the test's file and folder (under `D:\AI Projects\Tools\esypilot\runs\`) to their Recent lists. Claude's shell sees a private copy of the registry, so this could not be checked.
- **Security software and synthetic input**: nothing flagged it on this PC.

## 5a. What the real-app checks opened (step 9)

The owner approved plan item 3 ("OK for the tests to open their own Excel instance and their own File Explorer window on a test folder") and then said "Build it, then Step 9" in reply to the question whether to start step 9 with real Excel and File Explorer. The test opened these itself; it never inspected a window that was already open.

- Six runs used `--real-apps`: three in step 9 (`m2-s9`, `m2-s9b` and `m2-s9c`, the two reruns after fixing the extension match and the redaction) and three in step 11 (`s11-auto-1` to `-3`, for the Explorer timing target). The step 11 runs relied on the step 9 approval; the owner was not asked again.
- Each run opened one File Explorer window (`explorer.exe <run folder>\explorer-test`, three test files) and one separate Excel process (`EXCEL.EXE /x /r <run folder>\excel-test.csv`). It read them, then closed only those: the Explorer window by a close message, Excel by closing its window, after which it ended by itself every time (never forced).
- Before each run no Excel process was running. In the step 11 runs one File Explorer window was already open; it was left alone and still open afterwards. Nothing was typed or clicked in either app.
- Every automation run, routine or not, also launches Calculator (step 3) and closes it only when the test started it.

## 6. Open items

- Step 10: the Outlook spike, then its report (go, go with Graph, or rethink).
- The manual interruption test (`--interrupt-test`), run by the owner.
- Milestone 1 manual checks: Esc twice with EsyPilot in front, and Win+Alt+Space against the Start menu (`docs/testing/m1-manual-checks.md`).
- The approval card and the grant screens arrive with the agent (Milestone 4); until then nothing can approve an R2 action or grant an app.

## 7. Decisions

D-030, D-031 and D-032 were accepted with the plan. No new decisions.

## Appendix: test inventory

**Automation test** (`esypilot --automation-test <file> [--real-apps]`): 56 checks and 2 diagnostics, 58 entries in its result file (after the review fix; before it, 55 and 1).

| Area | Checks |
|---|---|
| Fixture (2) | fixture_starts, fixture_closes |
| Memory (1) | uia_memory_at_idle |
| Windows (3) | windows_finds_fixture_by_process, windows_leaves_out_esypilot, windows_skips_hidden |
| Apps (5) | apps_match_start_menu, apps_find_by_name, apps_launch_store_app, apps_closes_what_it_started, apps_focus_window |
| UI Automation and hung apps (7) | uia_reads_a_window, fixture_hangs_on_request, uia_hung_app_times_out, uia_fresh_worker_serves_next_call, uia_own_timeout_on_hung_app, uia_esypilot_keeps_answering, uia_lost_workers_finish |
| Snapshots (7) | snapshot_has_every_control, snapshot_reads_state_and_text, snapshot_never_reads_passwords, snapshot_ids_in_order, snapshot_time, snapshot_finds_elements_again, snapshot_stale_when_gone |
| Control tools and gate (12) | tool_set_text_reads_back, tool_refuses_read_only_disabled_password, tool_invoke_verified, tool_toggle_verified, tool_select_verified, tool_expand_collapse_verified, tool_navigate_menu_verified, tool_focus_and_focused_control, tool_read_text, tool_consequential_refused_without_approval, tool_dialog_opens_and_closes, tool_needs_app_permission |
| Keyboard and mouse (8) | keys_type_unicode_reads_back, keys_chord_then_type, keys_type_line_breaks, keys_refuse_password_and_enter_on_send, keys_no_leak_when_window_changes, keys_no_leak_when_focus_moves, mouse_click_and_pointer_returns, mouse_refuses_consequential (the review fix replaced keys_stop_when_window_changes with the two no-leak checks) |
| OCR (2) | ocr_reads_known_text, ocr_refuses_closed_window |
| Files (3) | files_search_in_granted_folder, files_refuse_outside_and_programs, files_recent_items_listed |
| Inspector (2) | inspector_redacts_content, inspector_unknown_target |
| Real apps, only with `--real-apps` (4) | real_explorer_snapshot, real_explorer_closed_only_its_window, real_excel_snapshot, real_excel_quit_only_its_instance |
| Diagnostics, no pass or fail (2) | diag_person_input_during_test, diag_leak_without_gate (the old typing path, counted only, to show the root cause) |

With `--real-apps`: 56 pass. Without it (a routine run): the 4 real-app checks are replaced by one `real_apps` entry marked skipped ("not requested"), so 52 pass, 1 skipped, 2 diagnostics.

**Manual interruption test** (`esypilot --interrupt-test <file>`, run by the owner): manual_key_stops_typing, manual_click_stops_typing.

**Milestone 1 self-test** (`esypilot --self-test <file>`): 16 checks and 1 diagnostic (diag_esc_with_esypilot_in_front), unchanged from Milestone 1.

**Unit tests** (`cargo test --offline`): 24.
