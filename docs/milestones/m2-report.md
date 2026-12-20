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

## 1. What was built

| Part | Where | Notes |
|---|---|---|
| Window list | `automation/windows.rs` | Visible, uncloaked top-level windows with program and elevation; EsyPilot's own left out |
| Apps | `automation/apps.rs` | Start menu (Shell AppsFolder) and App Paths; launch, Store apps by app id; brought to the front |
| UI Automation worker pool | `automation/uia.rs` | MTA threads with connection (2 s) and transaction (5 s) timeouts and a deadline guard that replaces a stuck worker (at most 4 lost) |
| Snapshots | `automation/snapshot.rs` | One cached tree read, pruned to what matters (depth 25, 400 nodes), ids `e1…`; finding an element again by runtime id, then by selector; password values never read |
| Control tools | `automation/tools.rs` | Set text, press, switch, select, expand, focus, read, menus, focused control; each one finds its element again, passes the gate and reads back its effect |
| Risk gate and grants | `automation/tools.rs`, `automation/permits.rs`, `storage.rs` migration 2 | R2 words in English, French and German, Enter in messaging apps; an `Approval` that nothing in Milestone 2 can create; app and folder grants, default deny |
| Keyboard and mouse fallbacks | `automation/input.rs`, `keyhook.rs` | Unicode input in 4-unit chunks behind a foreground and person check; the person's own keys, clicks and wheel counted (counts only); the pointer put back after a click |
| OCR | `automation/ocr.rs` | Windows.Media.Ocr on a PrintWindow picture of the target window only, doubled when small |
| Files | `automation/files.rs` | Search inside granted folders (bounded, never through junctions), Recent items, open with the default app; programs and scripts refused (D-032) |
| Developer inspector | `automation/inspect.rs` | `esypilot --inspect <process id or app id> <out.json>`; redacted (D-031) |
| Automation test | `automation/suite.rs`, `scripts/fixture/fixture.ps1`, `scripts/m2.sh` | `esypilot --automation-test <file> [--real-apps]`; `measure.ps1 -Mode automation-test [-RealApps]` |

Dependencies: none added. Only more features of the `windows` 0.62 crate already in the offline cache (the plan's list, plus `Win32_Storage_FileSystem` for reading shortcut targets). `schemars` tool schemas wait for the model (Milestone 3), since nothing consumes them yet.

## 2. Tests

The automation test (`measure.ps1 -Mode automation-test -RealApps`) ran three times on the final build: **55 checks passed and 0 failed each time**, plus one diagnostic (the person pressed no key and clicked nothing during the keyboard checks). Everything runs on the test's own fixture window unless it says otherwise.

| Area | Checks | Result |
|---|---|---|
| Fixture | Starts, is found by the process id it reports, closes by itself | Pass |
| Windows | The fixture found by process; EsyPilot's own windows left out; a hidden window skipped | Pass (6 windows, 0 elevated) |
| Apps | Start menu count equals the Shell's (170, 62 Store), plus 50 from App Paths; "calculator" found; Calculator launched, in front, closed only when the test started it; windows brought forward | Pass |
| Hung apps | The fixture hangs (Windows agrees); the call gives "not responding" after 1504 ms with a 1 s deadline; a fresh worker answers in 94 ms; UI Automation's own timeout is mapped too; EsyPilot's window answered 93 of 93 pings, slowest 0 ms; lost workers finish | Pass |
| Snapshots | Every expected control (47 of 49 kept); disabled state, "Löschen" and read-only text read; the password never read; ids `e1…e47`; time; found again by runtime id, then by selector after a rebuild; "stale" when removed | Pass |
| Control tools | Set text with read-back (Unicode too); read-only, disabled and password refused; press with an expected change; switch on and off; radio and list selection; expand and collapse; menu File > Recent > Report.txt; focus and focused control; read text; a dialog opened and closed | Pass |
| Risk gate and grants | Send, Delete, Submit, Envoyer, Löschen, Senden refused with no effect; nothing works without the app granted | Pass |
| Keyboard and mouse | Unicode typed and read back; a chord then typing; line breaks; password and Enter on Send refused; typing stops when another window comes forward (at most one 4-unit chunk reaches it); a click lands and the pointer returns; a click on Delete refused | Pass |
| OCR | Known text read, every line inside the window, the password never; a closed window refused | Pass (about 230 ms) |
| Files | Search inside the granted folder; outside, programs and scripts refused; missing file reported; Recent items read (counts only) | Pass |
| Inspector | Run as its own process: labels kept, the read-only text, title and list entries redacted, nothing of the content in the file; an unknown app id gives "not found" | Pass |
| Real File Explorer (step 9) | Its own window on its own folder: the three test files listed; closed alone, the shell and other Explorer windows untouched | Pass |
| Real Excel (step 9) | Its own instance (`/x /r`) on its own CSV: the ribbon and a cell read; quit by closing its window, other Excel processes untouched | Pass |

Unit tests: 23 pass (`cargo test --offline`), among them the risk classifier in three languages, the redaction, the file search through a junction and the grants.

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
- **The foreground guard cannot be perfect.** Typing stops when another window comes forward, but keys already queued go to whichever window is in front when Windows delivers them. With 4-unit chunks, at most one chunk reached the other window (3 and 4 characters in two runs). The keyboard is the fallback; the normal path sets the value through UI Automation and sends no keys.
- **OCR and small text.** Windows OCR missed text under about 20 px, which is how DPI-unaware apps print at 192 dpi. Doubling the picture fixed it: every expected word, including the disabled button and "Löschen".
- **Redaction needed a second rule.** Real snapshots showed content in labels and ids: Explorer's Refresh button quotes the folder, Excel names automation ids after the file. Every content word is now masked wherever it is repeated. This hides a little too much (a word of the window title, such as "Excel", is masked in labels too), which is the safe side.
- **Explorer hides known extensions**, so file names are matched with or without them.
- **Windows' foreground lock** keeps a launched app's window behind; launching now brings it forward and says so.

## 5. Not verified

- **Stopping when the person presses a key or clicks** is built (keyboard and mouse hooks count only the person's own input) but not tested by the automation: the test cannot act as a person, because its own input is marked as injected and ignored by design. During the keyboard checks the counter stayed at 0. It needs a manual check.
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
- Milestone 1 manual checks: Esc twice with EsyPilot in front, and Win+Alt+Space against the Start menu (`docs/testing/m1-manual-checks.md`).
- The approval card and the grant screens arrive with the agent (Milestone 4); until then nothing can approve an R2 action or grant an app.

## 7. Decisions

D-030, D-031 and D-032 were accepted with the plan. No new decisions.

## Appendix: test inventory

**Automation test** (`esypilot --automation-test <file> [--real-apps]`): 55 checks and 1 diagnostic, 56 entries in its result file.

| Area | Checks |
|---|---|
| Fixture (2) | fixture_starts, fixture_closes |
| Memory (1) | uia_memory_at_idle |
| Windows (3) | windows_finds_fixture_by_process, windows_leaves_out_esypilot, windows_skips_hidden |
| Apps (5) | apps_match_start_menu, apps_find_by_name, apps_launch_store_app, apps_closes_what_it_started, apps_focus_window |
| UI Automation and hung apps (7) | uia_reads_a_window, fixture_hangs_on_request, uia_hung_app_times_out, uia_fresh_worker_serves_next_call, uia_own_timeout_on_hung_app, uia_esypilot_keeps_answering, uia_lost_workers_finish |
| Snapshots (7) | snapshot_has_every_control, snapshot_reads_state_and_text, snapshot_never_reads_passwords, snapshot_ids_in_order, snapshot_time, snapshot_finds_elements_again, snapshot_stale_when_gone |
| Control tools and gate (12) | tool_set_text_reads_back, tool_refuses_read_only_disabled_password, tool_invoke_verified, tool_toggle_verified, tool_select_verified, tool_expand_collapse_verified, tool_navigate_menu_verified, tool_focus_and_focused_control, tool_read_text, tool_consequential_refused_without_approval, tool_dialog_opens_and_closes, tool_needs_app_permission |
| Keyboard and mouse (7) | keys_type_unicode_reads_back, keys_chord_then_type, keys_type_line_breaks, keys_refuse_password_and_enter_on_send, keys_stop_when_window_changes, mouse_click_and_pointer_returns, mouse_refuses_consequential |
| OCR (2) | ocr_reads_known_text, ocr_refuses_closed_window |
| Files (3) | files_search_in_granted_folder, files_refuse_outside_and_programs, files_recent_items_listed |
| Inspector (2) | inspector_redacts_content, inspector_unknown_target |
| Real apps, only with `--real-apps` (4) | real_explorer_snapshot, real_explorer_closed_only_its_window, real_excel_snapshot, real_excel_quit_only_its_instance |
| Diagnostic, no pass or fail (1) | diag_person_input_during_test |

With `--real-apps`: 55 pass. Without it (a routine run): the 4 real-app checks are replaced by one `real_apps` entry marked skipped ("not requested"), so 51 pass, 1 skipped, 1 diagnostic.

**Milestone 1 self-test** (`esypilot --self-test <file>`): 16 checks and 1 diagnostic (diag_esc_with_esypilot_in_front), unchanged from Milestone 1.

**Unit tests** (`cargo test --offline`): 23.
