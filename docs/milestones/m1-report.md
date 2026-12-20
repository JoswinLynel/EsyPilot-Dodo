# Milestone 1 report: desktop foundation

Date: 20 December 2026, revised the same day after the owner's review (shortcut, Esc twice, memory, acrylic). **Approved by the owner on 20 December 2026** and merged into main; the manual checks in section 6 are still open. Branch `milestone-1`. Scope from the [roadmap](roadmap.md#milestone-1-desktop-foundation): the app, its three windows, storage, logs, the shortcut and Esc twice, measured. **EsyPilot cannot do tasks yet**: there is no AI provider (Milestone 3) and no Windows automation (Milestone 2). Nothing here is mock evidence of either.

## 1. What was built

| Part | Where | Notes |
|---|---|---|
| Main window: Home, Tasks, Insights, Dodo, Settings, Help | `src/main/` | Empty and first-run states only; tasks arrive later |
| Dodo window: Dodo, the capsule, the panel | `src/dodo/` | One transparent window; never takes focus at rest (D-025) |
| Dodo character pack and animator | `src/dodo/character.ts`, `animator.ts`, `packs/placeholder.ts`, `view.tsx` | Placeholder art; the finished Dodo replaces one file (D-021) |
| Agent cursor | `src-tauri/src/overlay.rs` | Native window with the owner's traced arrow; click-through; left out of screen captures |
| Settings in SQLite with recovery | `src-tauri/src/storage.rs` | Show Dodo, agent cursor, shortcut, Dodo's colour (D-024, D-026) |
| Daily logs, kept 7 days | `src-tauri/src/logs.rs` | D-023 |
| Shortcut: hold to talk, tap to type | `src-tauri/src/main.rs`, `src/main/main.tsx` | Win+Alt+Space by default; changed in Settings; a taken one is refused (D-028) |
| Esc twice | `src-tauri/src/keyhook.rs` | Low-level hook; only "was it Esc" leaves the hook |
| Tray, single instance, power-throttling opt-out, capabilities per window | `src-tauri/` | The Dodo window cannot change settings |
| Self-test and resource sampler | `src-tauri/src/selftest.rs`, `scripts/` | `esypilot --self-test <file>`, `scripts/measure.ps1` |

No new dependencies beyond the versions EsyType already uses on this PC; builds run offline.

## 2. The redesign (owner, 20 December 2026)

The owner found the first build looked exactly like EsyType and asked for a full change, then approved a green and white design with iOS-style glass on a design canvas. Built as approved: [design direction](../design/direction.md), decision D-026.

- White pages and moss green; a morning field with Dodo on Home and the Dodo page; glass only on the sidebar, the ask bar, the capsule and the panel.
- Dodo is a soft mound with glossy eyes in four colours (mint, sky, peach, stone), chosen in Settings and saved like any setting.
- The capsule is the owner's picture: dark green glass, Dodo's face, "EsyPilot" and the state.
- Differences from the canvas, because Milestone 1 has no tasks: Home shows the first-run state (no sample tasks, no quick-task buttons, "AI not set up" instead of a mode menu), and the ask bar says tasks start once an AI provider is chosen. No button leads to a feature that does not exist yet.

## 3. Changes after the owner's review

1. **Shortcut (D-028).** New default: Win+Alt+Space. Ctrl+Alt+Space is taken on this PC, and so are three other Space combinations. Settings has a Change button that records the new keys. A shortcut another app owns is refused with that reason, and the working one stays. If the saved shortcut cannot be registered at start, EsyPilot opens its window even when started with Windows. A warning then shows on every page and in the tray tooltip, with Change and Try again. Checked: started minimised with Ctrl+Alt+Space saved, the window opened with the warning.
2. **Esc twice.** Explained in section 6, with a [manual test](../testing/m1-manual-checks.md). Not called verified for an EsyPilot window in front.
3. **Memory.** Investigated in section 5 and recorded as D-029.
4. **Acrylic.** Left as a documented follow-up (section 6); nothing added to Milestone 1.
5. **A bug found and fixed on the way: Dodo disappeared after its panel closed.** The window library still counted Dodo's window as hidden, because EsyPilot shows it with a direct Windows call. When closing the panel made the window unfocusable again, the library rewrote the window's style as hidden. In use, that meant tapping the shortcut or clicking Dodo, then closing the panel, left no Dodo on the desktop until a setting changed. Fix: `dodo_layout` also shows the window through Tauri, which shows it without activating it, since it was built unfocused. The earlier self-test missed this because it could not picture Dodo on screen. It now can (next section), and checks Dodo stays drawn throughout the run.

Nothing that worked was removed. Every earlier check still runs and passes.

## 4. Tests

Unit tests: `cargo test`: 11 passed (new: shortcuts need Ctrl, Alt or Win). Front end: TypeScript check and Vite build clean.

Self-test of the release build (`D:\AI Projects\Tools\esypilot\runs\m1-r9`): 16 checks, all pass, plus one diagnostic that is not counted.

| Check | Result |
|---|---|
| All three windows exist | Pass |
| Dodo cannot be activated at rest | Pass |
| Dodo never takes focus when it changes (24 samples over state changes, resizes, Dodo and capsule) | Pass, 0 focus losses |
| The panel takes focus only while open, and gives it back | Pass |
| The Dodo window is refused `save_settings`; the main window is allowed | Pass |
| The agent cursor is click-through | Pass |
| The agent cursor is absent from screen captures | Pass: 0 arrow pixels excluded, 1388 with the exclusion off (control) |
| The agent cursor moves smoothly | Pass: 96 frames, median 16.7 ms, 95th percentile 17.2 ms, longest 17.7 ms |
| The agent cursor on every monitor | Pass (1 monitor at 192 dpi; mixed DPI not available on this PC) |
| Esc twice, pressed in another app's window: two quick presses stop, two presses 960 ms apart do not | Pass: 1 stop, 0 stops, the hook saw all 8 key events |
| Shortcut: hold to talk, tap to type, with the default Win+Alt+Space | Pass |
| **New:** a shortcut another app owns is refused, not saved, and the working one keeps working | Pass (the check takes Ctrl+Alt+J itself first, standing in for the other app) |
| Today's log written | Pass |
| **New:** Dodo stays drawn on screen through the run (pictured six times) | Pass |
| **New:** Dodo's background is transparent and Dodo is drawn: at rest, listening, panel, capsule | Pass |
| Main window closed: the core, Dodo and the shortcut keep running | Pass |
| Diagnostic: Esc twice sent from EsyPilot with its own window in front | The hook saw 0 of 4 key events (section 6) |

**Pictures.** The main window is printed by itself. Dodo is now pictured on screen: the self-test puts a plain window of its own directly beneath Dodo first, so the picture can hold only Dodo and that window, nothing else of the screen. This is how the panel was seen built for the first time; it matches the design.

## 5. Memory

### Baseline

Release build, this PC (i5-11320H, 15.8 GB), median and range over each phase, from the self-test's sampler. CPU is a share of the whole machine.

| Phase | Seconds | CPU %, median (range) | Working set MB, sum | Private MB, sum | Processes |
|---|---|---|---|---|---|
| Idle, main window open | 24 | 0.32 (0.00 to 4.09) | 538 (536 to 625) | 262 (259 to 343) | 8 |
| Busy | 16 | 3.11 (2.51 to 4.68) | 537 (536 to 540) | 259 (258 to 262) | 8 |
| Idle after busy | 15 | 0.31 (0.00 to 3.54) | 540 | 261 (261 to 262) | 8 |
| Idle, main window closed | 25 | 0.00 (0.00 to 1.72) | 421 (408 to 466) | 182 (170 to 229) | 7 |

Busy means the agent cursor moving between points and Dodo animating while listening.

**What the 531 MB was.** The working sets of all eight processes added together. Most of that is the same WebView2 program files mapped into each process and counted again for each one. The number Task Manager shows, private working set, is lower:

| Process | Private working set MB | Working set MB |
|---|---|---|
| WebView2 GPU process | 104 | 159 |
| WebView2 browser | 24 | 107 |
| Renderer, main window | 18 | 68 |
| Renderer, Dodo | 13 | 57 |
| Network service | 7 | 39 |
| esypilot.exe (the Rust core) | 5 | 30 |
| Storage service | 3 | 20 |
| Crash handler | 2 | 19 |
| **Total** | **176** | 499 |

### What was tried

| Setting | Private working set, main open / closed | Notes |
|---|---|---|
| As built | 175 / 161 MB | |
| One renderer for both windows | 165 / 162 MB | Saves 10 MB only with the main window open, and ties the windows together. Not worth it |
| GPU off (`--disable-gpu`) | 99 / 86 MB | All 16 checks pass, the pictures are identical apart from animation frames, CPU within noise (0.70 % idle, 3.46 % busy in the self-test run) |

**Recommendation: defer GPU-off (D-029).** Turning the GPU off saves about 75 MB. Software rendering then puts the glass blur and every animation on the CPU, and Milestone 1 has no real workload to measure that against. Measure both ways in Milestone 4, with tasks, the step list and speech running. Switching it on is one line. Closing the main window already frees about 80 MB of private memory, and EsyPilot keeps working from the tray.

## 6. Esc twice: what is known

How it works: EsyPilot installs a low-level keyboard hook. Windows calls it for every key press, whichever app is in front, before the app sees the key. EsyPilot looks only at whether the key was Esc and when.

Proven on this PC: Esc pressed twice in another app's window stops EsyPilot, and two presses far apart do not. This is the case Esc twice exists for: stopping EsyPilot while it works in Outlook or Excel.

Not proven: Esc with an EsyPilot window in front, its main window or Dodo's panel. When the self-test sent keys while an EsyPilot window was in front, Windows called no keyboard hook at all: not EsyPilot's, and not a separate test program's. The cause is not found. Sent keys are not physical presses, and Windows treats them differently in places. EsyPilot was also started from Claude's shell, which runs programs in a private sandbox. So this stays **unverified** until the owner runs the [manual checks](../testing/m1-manual-checks.md). They take five minutes, nothing in them can change or send anything, and they also check that the new default shortcut does not open the Start menu.

## 7. Open items

1. **Esc twice with an EsyPilot window in front**: the manual checks above.
2. **Win+Alt+Space and the Start menu**: the self-test passes, but sent keys are not physical presses; in the manual checks.
3. **Glass over other apps (acrylic).** The capsule and panel are nearly solid, because CSS cannot blur other apps' windows. Windows 11 acrylic through the `windows` crate EsyPilot already uses is the way. Deferred as a follow-up; not tried with the transparent Dodo window.
4. **GPU-off rendering**: decide in Milestone 4 (D-029).
5. **Mixed-DPI monitors** were not tested: this PC has one screen.

## 8. Decisions added

D-020 to D-029 in the [decision log](../decisions/README.md): the arrow is only the cursor, Dodo's character pack, the core sends only the state, the small log rotator, settings with recovery, the panel and focus, the redesign, how Esc twice is tested, the shortcut, and memory. D-013 (old shortcut) and D-015 (house chrome) are marked as replaced.
