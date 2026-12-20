# Milestone 1 report: desktop foundation

Date: 20 December 2026. Branch `milestone-1`. Scope from the [roadmap](roadmap.md#milestone-1-desktop-foundation): the app, its three windows, storage, logs, the shortcut and Esc twice, measured. **EsyPilot cannot do tasks yet**: there is no AI provider (Milestone 3) and no Windows automation (Milestone 2). Nothing here is mock evidence of either.

## 1. What was built

| Part | Where | Notes |
|---|---|---|
| Main window: Home, Tasks, Insights, Dodo, Settings, Help | `src/main/` | Empty and first-run states only; tasks arrive later |
| Dodo window: Dodo, the capsule, the panel | `src/dodo/` | One transparent window; never takes focus at rest (D-025) |
| Dodo character pack and animator | `src/dodo/character.ts`, `animator.ts`, `packs/placeholder.ts`, `view.tsx` | Placeholder art; the finished Dodo replaces one file (D-021) |
| Agent cursor | `src-tauri/src/overlay.rs` | Native window with the owner's traced arrow; click-through; left out of screen captures |
| Settings in SQLite with recovery | `src-tauri/src/storage.rs` | Show Dodo, agent cursor, shortcut, Dodo's colour (D-024, D-026) |
| Daily logs, kept 7 days | `src-tauri/src/logs.rs` | D-023 |
| Shortcut: hold to talk, tap to type | `src-tauri/src/main.rs` | Ctrl+Alt+Space by default |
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

## 3. Tests

Unit tests: `cargo test`: 10 passed. Front end: TypeScript check and Vite build clean.

Self-test of the release build (`D:\AI Projects\Tools\esypilot\runs\m1-final`), 13 checks:

| Check | Result |
|---|---|
| All three windows exist | Pass |
| Dodo cannot be activated at rest | Pass |
| Dodo never takes focus when it changes (24 samples over state changes, resizes, Dodo and capsule) | Pass, 0 focus losses |
| The panel takes focus only while open, and gives it back | Pass |
| The Dodo window is refused `save_settings`; the main window is allowed | Pass |
| The agent cursor is click-through | Pass |
| The agent cursor is absent from screen captures | Pass: 0 arrow pixels excluded, 1388 with the exclusion off (control) |
| The agent cursor moves smoothly | Pass: 96 frames, median 16.7 ms, 95th percentile 17.3 ms, longest 23.5 ms |
| The agent cursor on every monitor | Pass (1 monitor at 192 dpi; mixed DPI not available on this PC) |
| Esc twice stops; two presses 960 ms apart do not | Pass: 1 stop, 0 stops, the hook saw all 8 key events |
| Shortcut: hold to talk, tap to type | Pass with Ctrl+Alt+F10, because another app on this PC owns Ctrl+Alt+Space; the window then says the shortcut does nothing |
| Today's log written | Pass |
| Main window closed: the core, Dodo and the shortcut keep running | Pass |

Screens were checked from the self-test's pictures of the main window (Home, Dodo, Settings) and the capsule. The panel cannot be pictured this way: Windows prints Dodo's transparent window black, and a screen copy leaves it out because EsyPilot keeps its overlays out of captures. The panel was checked in code only.

## 4. Measurements

Release build, this PC (i5-11320H, 15.8 GB), median and range over each phase. CPU is a share of the whole machine. Working set and private memory are the sum over EsyPilot and its WebView2 processes.

| Phase | Seconds | CPU %, median (range) | Working set MB, median (range) | Private MB, median (range) | Processes |
|---|---|---|---|---|---|
| Idle, main window open | 24 | 0.23 (0.00 to 4.02) | 531 (531 to 611) | 256 (256 to 340) | 8 |
| Busy | 16 | 2.74 (1.22 to 3.92) | 530 (526 to 531) | 253 (251 to 256) | 8 |
| Idle after busy | 15 | 0.31 (0.00 to 2.54) | 531 (531 to 532) | 254 (253 to 255) | 8 |
| Idle, main window closed | 25 | 0.00 (0.00 to 2.71) | 416 (416 to 462) | 180 (179 to 226) | 7 |

Busy means the agent cursor moving between points and Dodo animating while listening. Closing the main window frees about 115 MB of working set, 76 MB of private memory and one process.

## 5. Open items

1. **Esc twice while an EsyPilot window is in front** (D-027). On this PC, keys sent while an EsyPilot window was in front, and any keys the EsyPilot program sent, reached no keyboard hook at all, EsyPilot's or another program's. Keys pressed with another app in front work, which is the case that matters while EsyPilot works in an app. Whether real presses reach the hook with EsyPilot in front needs one manual check: press Esc twice with the EsyPilot window in front and look for "Esc twice" in the log.
2. **Ctrl+Alt+Space is taken on this PC** by another running app (ChatGPT, Wispr Flow or EsyType). Changing the shortcut in the window comes with the setup work; for now Settings says it does nothing.
3. **Glass over other apps.** The capsule and panel are nearly solid because CSS cannot blur other windows. Windows 11 acrylic through the existing `windows` crate is the way; not tried yet with the transparent Dodo window.
4. **Mixed-DPI monitors** were not tested: this PC has one screen.

## 6. Decisions added

D-020 to D-027 in the [decision log](../decisions/README.md): the arrow is only the cursor, Dodo's character pack, the core sends only the state, the small log rotator, settings with recovery, the panel and focus, the redesign, and how Esc twice is tested.
