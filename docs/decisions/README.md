# Decision log

Each decision: status, the choice, the alternatives considered, and why. "Owner" means the decision changes product behaviour, privacy or design and waits for the owner. All are from Milestone 0, 19 December 2026. The owner approved Milestone 0 with the recommendations on 19 December 2026: every decision is accepted except D-011 (Dodo art) and D-016 (Outlook account and test mailbox), which stay open until Milestones 4 and 2. Also accepted: the stage sentence "Ask once. See every step." and the roadmap changes (Outlook spike in Milestone 2, new Milestone 6.5).

| ID | Decision | Status |
|---|---|---|
| D-001 | One Rust core process; windows are views | Accepted |
| D-002 | Keep Tauri 2, React, TypeScript and Rust | Accepted |
| D-003 | The secondary cursor is a native window | Accepted |
| D-004 | UI Automation through the `windows` crate | Accepted |
| D-005 | App adapters plus generic tools; elements by id | Accepted |
| D-006 | Three provider adapters | Replaced by D-036 |
| D-007 | Keys in Credential Manager through `windows` | Accepted |
| D-008 | SQLite in Rust only | Accepted |
| D-009 | Local Whisper, batch on release, Base default | Accepted |
| D-010 | Windows OneCore voices for speech | Accepted |
| D-011 | Dodo as sprite packs; reduced first customisation; art pipeline | **Owner** |
| D-012 | Approvals bound to the payload; no auto-proceed on consequential steps | Accepted |
| D-013 | Default shortcut Ctrl+Alt+Space | Replaced by D-028 |
| D-014 | Dodo is the companion; the arrow is the cursor and the fallback capsule | Accepted (owner) |
| D-015 | House chrome; sage green only for EsyPilot's identity | Replaced by D-026 |
| D-016 | Outlook: new Outlook through UI Automation first | Replaced by D-064: Gmail |
| D-017 | No browser or web-mail automation in the first release | Accepted |
| D-018 | No payments or purchases in the first release | Accepted (owner) |
| D-019 | Locations | Accepted |
| D-020 | The arrow is only the agent cursor; the capsule uses the wordmark | Accepted (owner, 19 Dec) |
| D-021 | Dodo's look lives in a character pack behind one interface, in the Dodo window only | Accepted (owner, 19 Dec) |
| D-022 | The Rust core tells Dodo only the assistant state and sizes Dodo's window on request | Accepted (owner, 19 Dec) |
| D-023 | A small log rotator instead of `tracing` for now | Accepted |
| D-024 | Settings in SQLite, read key by key, with recovery | Accepted |
| D-025 | Dodo's panel is part of the Dodo window and takes focus only while open | Accepted |
| D-026 | EsyPilot's own look: white and moss green, glass only where it floats | Accepted (owner, 20 Dec) |
| D-027 | Esc twice is tested with keys from another process and window | Accepted; one manual check open |
| D-028 | Win+Alt+Space by default; the shortcut is the person's to change, and never silently dead | Accepted (owner, with Milestone 1, 20 Dec) |
| D-029 | Memory: baseline recorded, GPU-off rendering measured and deferred | Accepted (owner, with Milestone 1, 20 Dec) |
| D-030 | Milestone 2's engine is reachable only from the self-test and the developer inspector | Accepted (owner, 20 Dec) |
| D-031 | The inspector hides content text by default; real-app snapshots stay out of the repository | Accepted (owner, 20 Dec) |
| D-032 | File tools find and open only, until folder grants have screens | Accepted (owner, 20 Dec) |
| D-033 | Any input that is not EsyPilot's own stops automation; a heartbeat proves the hooks | Accepted (owner, with Milestone 2, 25 Dec) |
| D-034 | Raw Input watches the person's devices beside the hooks; Esc twice uses it | Accepted (owner, with Milestone 2, 25 Dec) |
| D-035 | EsyPilot never borrows the real mouse pointer without the person's OK | Rule from the owner (21 Dec); how to ask: D-045 |
| D-036 | Four provider adapters: OpenAI through Responses, Gemini through Interactions | Accepted (owner, 25 Dec) |
| D-037 | EsyPilot keeps the conversation and asks providers not to store it | Accepted (owner, 25 Dec) |
| D-038 | Tools are handed over only after the whole reply has ended properly | Accepted (owner, 25 Dec) |
| D-039 | `reqwest` with `rustls` and `ring` for provider connections | Accepted (owner, 25 Dec) |
| D-040 | An adapter without a key to test it is not built or offered | Accepted (owner, 25 Dec) |
| D-041 | A key enters through the main window once and never comes out | Accepted (owner, 25 Dec) |
| D-042 | EsyPilot brings a window to the front only in ways Windows permits | Accepted (owner, 25 Dec) |
| D-043 | Each task has a limit: 300,000 tokens sent, 20,000 received, 40 steps, 10 minutes of work | Accepted (owner, 25 Dec) |
| D-044 | The model sees 20 tools | Accepted (owner, 25 Dec) |
| D-045 | The real mouse pointer is borrowed only after asking, every time | Accepted (owner, 25 Dec) |
| D-046 | Permission for an app is once, always or no, and belongs to the provider named on the card | Accepted (owner, 25 Dec) |
| D-047 | Risky steps are approved by click or key only | Accepted (owner, 25 Dec) |
| D-048 | Attachments move to Milestone 5 | Accepted (owner, 25 Dec) |
| D-049 | A task keeps its request, steps, approvals and timings for 30 days, and nothing else | Accepted (owner, 25 Dec) |
| D-050 | UI Automation's "set focus" is used only in the window already in front | Accepted (owner, 29 Dec) |
| D-051 | Opening an app or bringing it forward needs no permission card; reading or using it does | Changed by D-060 for apps the person did not name |
| D-052 | Browsers and Windows Settings can be opened, not operated | Accepted; follows from D-017 |
| D-053 | The model says beforehand what will show that a press worked, and only something new counts | Accepted |
| D-054 | The model uses short ids EsyPilot gave out, never paths or programs of its own | Accepted |
| D-055 | One paid test mode may read the person's saved key, and reaches only test windows | Accepted (owner agreed to the paid tests, 29 Dec) |
| D-056 | A new text named after a press can confirm it, and the person is shown which | Accepted; reported to the owner with step 4 |
| D-057 | Tasks use `low` reasoning on 3.8 Flash | Accepted, as planned |
| D-058 | How the panel and its cards behave: "For this task" first, a card never takes the keyboard, up to 560 px, the request put back | Accepted (owner, 30 Dec) |
| D-059 | Excel cells are filled through Excel's own sheet object; a formula always asks | Accepted; reported to the owner with step 7 |
| D-060 | Opening an app the person did not name asks every time | Accepted (owner, 30 Dec) |
| D-061 | Voice in: `whisper-rs` and `cpal`, a short window with a check for repetition, and the microphone opened at the press | Accepted (owner agreed to the libraries and model files, 30 Dec); the rest reported with step 8 |
| D-062 | Voice out through Windows' own voices and `waveOut`; every action waits for the agent cursor to arrive | Accepted; reported to the owner with step 9, tried by the owner 30 Dec |
| D-063 | The graphics chip keeps drawing the windows (settles D-029) | Accepted (owner, with Milestone 4, 30 Dec) |
| D-064 | Email through Gmail instead of Outlook (settles D-016) | Accepted (owner, 30 Dec) |
| D-065 | Gmail: permission for drafts and contacts, none for the inbox | Accepted (owner, with the [Milestone 5 plan](../milestones/m5-plan.md), 30 Dec) |
| D-066 | The person and EsyPilot choose the recipient, never the model; contacts' addresses are not sent to the provider | Accepted (owner, with the plan, 30 Dec) |
| D-067 | Google registration: the person's own, in Personal mode, from a test account | Accepted (owner, with the plan, 30 Dec) |
| D-068 | A click for every email: no "always", no sending by voice | Accepted (owner, with the plan, 30 Dec) |
| D-069 | Files attached by asking; the attach button moves to Milestone 6.5 (changes D-048) | Accepted (owner, with the plan, 30 Dec) |
| D-070 | Kept for 30 days: request, times, result, the draft's number; no address, subject or text | Accepted (owner, with the plan, 30 Dec) |
| D-071 | How the Gmail screens behave: steps fold while an email is on show, "send it" aloud sends nothing, no Stop once Google has the email, a draft with unknown content is not sent, Disconnect keeps the two codes | Accepted (owner, 30 Dec) |
| D-072 | Gmail through Google's own server for AI programs (MCP) instead of the direct service; saved contacts only | Accepted (owner, 30 Dec), see the [Milestone 5 plan, section 12](../milestones/m5-plan.md) |

## D-001 One Rust core process; windows are views

Choice: all behaviour lives in Rust; the `main` and `dodo` windows render and send requests. Alternatives: logic in TypeScript (would put keys and OS access near the webview), or several processes (more isolation, more moving parts, harder state sharing). Why: one task manager and session for every view, as the brief requires; the agent survives window crashes.

## D-002 Keep Tauri 2, React, TypeScript and Rust

Challenged rather than accepted by default. Weaknesses: WebView2 windows cost memory and are poor for frame-perfect overlays. Alternatives: WinUI 3 or WPF (native, but C# beside a Rust core, or a full rewrite of the core in C#), Electron (heavier). Why keep it: EsyType proves the whole stack on this PC (whisper.cpp, cpal, UI Automation, hooks, transparent always-on-top windows, installer), and the overlay weakness is handled by D-003.

## D-003 The secondary cursor is a native window

Choice: a layered, click-through, never-activated Win32 window drawn by Rust. Alternatives: a full-screen transparent WebView (expensive compositing on integrated graphics, interferes with full-screen apps), a small moving WebView (works, but adds a renderer process and lags behind fast moves). Why: smallest cost, exact positioning in physical pixels, and the cursor stays alive if a webview stalls.

## D-004 UI Automation through the `windows` crate

Choice: `CUIAutomation8` and patterns through `windows` 0.62, already used by EsyType. Alternative: the `uiautomation` wrapper crate (friendlier, but another dependency pinned to its own `windows` version, and less control over threading and timeouts). Why: EsyType's `caret.rs` already does initialisation, timeouts and the Text pattern this way.

## D-005 App adapters plus generic tools; elements by id

Choice: task-level tools for important apps, implemented in Rust; generic UIA tools for everything else; the model refers to elements by short ids from a pruned snapshot, never by coordinates. Alternative: a screenshot-and-click agent (what the brief rules out), or generic tools only (long, fragile click chains). Why: reliability and fewer model round trips.

## D-006 Three provider adapters

Choice: `anthropic`, `openai_compat` (OpenAI, OpenRouter, Groq and later local llama.cpp), `gemini`. Alternatives: one per brand (duplication), OpenAI-compatible for all (loses native tool streaming, caching and error detail). Why: covers the brief with the least code and sets up Local mode.

## D-007 Keys in Credential Manager through `windows`

Choice: `CredWriteW`/`CredReadW`; webviews never receive keys. Alternative: the `keyring` crate (fine, but unnecessary with `windows` already present).

## D-008 SQLite in Rust only

Choice: `rusqlite` bundled with `user_version` migrations. Alternative: `tauri-plugin-sql` (exposes SQL to the webviews). Why: smaller attack surface, matches EsyType.

## D-009 Local Whisper, batch on release, Base default

Choice: whisper-rs with Silero trimming, transcription on key release, Base by default, Tiny and Small offered. Alternatives: streaming recognition (Whisper is not built for it; heavy on four cores), cloud transcription (sends audio off the PC, against the brief), other engines (need downloads the owner has not approved). Consequence: about 2.5 s on this PC until the shortened-window work with a repetition guard is proven (Milestone 4).

## D-010 Windows OneCore voices for speech

Choice: WinRT `SpeechSynthesizer`, en-GB voice by default, behind a trait. Alternative: SAPI (older voices), neural voices (downloads; later).

## D-011 Dodo as sprite packs; reduced first customisation; art pipeline (owner)

Choice: Canvas 2D sprite sheets with a TypeScript state machine; characters as data packs; first release customisation limited to size, position, visibility, idle frequency, sounds, three or four colourways and up to two accessories. Alternatives: Lottie or Rive (vector look only), 3D engine (too heavy). Owner to decide: who produces the animation art (illustrator or 3D artist, or a Blender rig), and accepting the reduced first customisation.

## D-012 Approvals bound to the payload; no auto-proceed on consequential steps

Choice: approval cards show read-back content; approval is tied to its hash; countdowns only for reversible steps, off by default. Alternative: the Freefall-style countdown for everything (convenient, but a timeout is not consent).

## D-013 Default shortcut Ctrl+Alt+Space (owner)

EsyType owns Ctrl+Space and the single-key options Right Ctrl, Right Alt and Right Shift. Alt+Space is the window menu and is also used by other assistants. Proposed: hold Ctrl+Alt+Space to talk, tap to type; setup checks it is free. The owner may prefer another.

## D-014 Dodo is the companion; the arrow is the cursor and the fallback capsule (owner)

The master prompt makes the arrow icon the floating assistant; the Dodo brief makes Dodo the floating assistant and adds a separate cursor. Proposed: Dodo is the companion and conversation; the owner's arrow becomes the secondary cursor (it is already a cursor shape) and the compact capsule shown when Dodo is off. Both identities stay, each with one job.

## D-015 House chrome; sage green only for EsyPilot's identity (owner)

See [design direction](../design/direction.md#4-colour-where-sage-green-lives). Includes the choice of Dodo's default body colour (stone with sage scarf recommended, sage body as a colourway).

## D-016 Outlook: new Outlook through UI Automation first (owner input needed)

The development PC has only new Outlook, which has no COM automation. Choice: build the acceptance test on UI Automation, with a read-only spike in Milestone 2; classic Outlook through COM only when it can be tested; Graph optional later. Owner to say: which account is in new Outlook (Microsoft 365, Outlook.com, Gmail or IMAP), and provide a test mailbox and test contacts.

## D-017 No browser or web-mail automation in the first release

Chrome 136 and later refuse DevTools control of the normal profile; UI Automation over arbitrary websites is fragile. Later options: a browser extension, or mail APIs with the person's sign-in. Consequence: the interview-preparation workflow moves to its own later milestone.

## D-018 No payments or purchases in the first release (owner)

The brief allows them with confirmation. Proposed: excluded entirely until there is a reliable way to recognise them, because the cost of one mistake outweighs the convenience.

## D-019 Locations

Source in `D:\AI Projects\Projects\EsyPilot - Dodo` (this repository). App data in `%LOCALAPPDATA%\EsyAI\EsyPilot`. Build output, models and test tools on D: under `D:\AI Projects\Tools\esypilot\`, because C: has about 15 GB free.

## D-020 The arrow is only the agent cursor; the capsule uses the wordmark (owner, 19 Dec 2026)

Amends D-014. The owner's arrow, traced from the icon reference and turned to point right (`src-tauri/assets/arrow.json`), is used for the secondary agent cursor and nothing else: not Dodo, not the capsule. When Dodo is off, the capsule shows the wordmark "EsyPilot." and the assistant state in words.

## D-021 Dodo's look lives in a character pack behind one interface, in the Dodo window only (owner, 19 Dec 2026)

Dodo follows the owner's three character references: soft, rounded, blob-like and expressive, with large eyes, and customisable. A character pack (`src/dodo/packs/`) implements one small interface: its size and a function that draws a pose (mood, blink, where the eyes look, squash). The animator (`src/dodo/animator.ts`) turns the assistant state and idle timers into poses and draws only when something changes. Milestone 1 ships a placeholder pack drawn in code; the final art replaces that one file (a sprite pack implements the same interface). Body colour stays stone with a sage accent (D-015), and the colour is pack data so colourways do not need new art.

## D-022 The Rust core tells Dodo only the assistant state and sizes Dodo's window on request (owner, 19 Dec 2026)

The core emits `assistant://state` (idle, listening, stopped; later thinking, acting, waiting, done) and knows nothing about characters, frames or sizes. The Dodo page asks for its window size with `dodo_layout`, which the core clamps and places at the bottom right of the work area. A new character, or a different size, needs no Rust change.

## D-023 A small log rotator instead of `tracing` for now

`tracing-subscriber` and `tracing-appender` are not on this PC and would be downloads. Milestone 1 needs only daily files kept for 7 days, which is about forty lines (`src-tauri/src/logs.rs`). Revisit in Milestone 3 if stage timings need spans.

## D-024 Settings in SQLite, read key by key, with recovery

Settings are rows in the `settings` table (key, JSON value), so one bad value resets only that setting, and the window says which. A database that cannot be read is kept aside under a new name and a fresh one is started; the window says where the old one is. Migrations by `PRAGMA user_version`, one table at a time as milestones need them.

## D-025 Dodo's panel is part of the Dodo window and takes focus only while open

One window instead of two: at rest the window cannot be activated (`WS_EX_NOACTIVATE`), so clicking Dodo never takes focus from the person's app. Opening the panel makes the window focusable and focuses the text field; closing it makes it unfocusable again and gives focus back to the window that had it.


## D-026 EsyPilot's own look: white and moss green, glass only where it floats (owner, 20 Dec 2026)

Replaces the EsyAI house kit for EsyPilot (amends D-015 and the Milestone 0 design direction). The owner found that EsyPilot looked exactly like EsyType, asked for a full change without the house skill, then approved a green and white design with iOS-style glass. Details in [design direction](../design/direction.md).

- White pages, moss `#2f6b45` for the main action, Segoe UI Variable (built in), a morning field with Dodo as the one rich moment. Styles in `src/styles/pilot.css`; the house kit files and the Instrument Serif font are no longer in the project.
- Glass only on the floating layer (sidebar, ask bar, capsule, panel), with solid fallbacks for reduced transparency and more contrast. CSS cannot blur other apps behind the Dodo window, so the capsule and panel are nearly solid until Windows acrylic is tried there.
- Dodo's colour is a setting (`tone`: mint, sky, peach or stone; mint by default), saved in SQLite like the others and drawn only by the character pack. Amends D-015 (stone with a sage scarf) and D-021 (colour as pack data): packs now draw all four colours and a face for the capsule and panel.
- The capsule shows Dodo's face, "EsyPilot" and the state in words, on dark moss glass, after the owner's picture. Amends D-020, which had the wordmark in the capsule. The arrow stays the agent cursor only.

## D-027 Esc twice is tested with keys from another process and window

On the development PC, keys sent with `SendInput` by the EsyPilot program, and any keys sent while an EsyPilot window was in front, reached no low-level keyboard hook at all: not EsyPilot's, not a separate listener's, even with the hook just reinstalled. The same keys sent by a separate small program with its own window in front reached every hook, EsyPilot's included. The cause is not found. So the self-test starts a helper (`esypilot --press-esc <gap>`) that opens a window of its own, brings it to the front and presses Esc there, which is also the real case: Esc while EsyPilot works in another app. `src-tauri/examples/hooktest.rs` reproduces the hook check.

Open: whether real key presses reach the hook while an EsyPilot window is in front, with EsyPilot started outside Claude's sandboxed shell. The self-test keeps this as a diagnostic (`diag_esc_with_esypilot_in_front`, not counted), and the owner's [manual checks](../testing/m1-manual-checks.md) settle it. Until then it is not called verified.

## D-028 Win+Alt+Space by default; the shortcut is the person's to change, and never silently dead (owner, 20 Dec 2026)

Ctrl+Alt+Space, the earlier default (D-013), is taken on the development PC, as were Ctrl+Shift+Space, Ctrl+Win+Space and Win+Shift+Space (the last two by Windows' keyboard-layout switching). Checked free there: Win+Alt+Space, Ctrl+Alt+Shift+Space and several Ctrl+Alt letters. Win+Alt+Space becomes the default: it holds with one hand like the old one, Windows assigns it nothing, apps rarely use the Win key, and it cannot be AltGr, which types characters on many keyboards. Known clash: PowerToys Command Palette uses it by default.

No combination is free on every PC, so:
- Settings has a Change button that records the keys pressed. It needs Ctrl, Alt or Win, and refuses AltGr.
- A new shortcut is registered with Windows before it is saved. If another app has it, it is refused with that reason and the working shortcut stays.
- If the saved shortcut cannot be registered at start, EsyPilot opens its window even when started minimised. Every page shows a warning that names the shortcut, the tray tooltip says so, and Settings offers Change or Try again.

Not done: picking another default automatically when the default is taken. That would change a setting without the person's choice.

## D-029 Memory: baseline recorded, GPU-off rendering measured and deferred

The 531 MB idle figure in the first Milestone 1 report was the working sets of EsyPilot's eight processes added together. That counts memory the WebView2 processes share several times. Private working set, the measure Task Manager shows, was 175 MB with the main window open and 161 MB with it closed. The WebView2 GPU process is the largest single part, at about 104 MB.

Measured on this PC: `--disable-gpu` brings the private working set to 99 MB (86 MB with the main window closed), with all checks passing, identical pictures and CPU within noise. One renderer for both windows (`--renderer-process-limit=1`) saves about 10 MB and couples the windows; not worth it. GPU-off is deferred rather than adopted. Software rendering moves the glass blur and every animation onto the CPU, and Milestone 1 has no real workload to measure that against. Decide in Milestone 4, when tasks, the step list and speech can be measured both ways. It is one line (`additional_browser_args` on both windows), or the `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` environment variable for a trial.

## D-030 Milestone 2's engine is reachable only from the self-test and the developer inspector (owner, 20 Dec 2026)

Choice: in Milestone 2 the automation engine runs only through `--automation-test` and `--inspect`, command-line modes that the main window and Dodo cannot reach. No page offers tasks. Alternatives: a hidden developer page in the main window (easier to show, but a user-facing path to an engine with no approvals yet). Why: the approval card and the agent arrive in Milestone 4; until then nothing a person can press should drive other apps. See the [Milestone 2 plan](../milestones/m2-plan.md#4-how-the-engine-is-exercised-without-a-model).

## D-031 The inspector hides content text by default (owner, 20 Dec 2026)

Choice: `--inspect` keeps control labels, automation ids, control types and patterns, and replaces content text (subjects, senders, cell values, file names) with its length. Snapshots of real apps are written under `D:\AI Projects\Tools\esypilot\runs\` and never committed. Alternatives: full snapshots, deleted after the study (easy to forget, and they would hold the owner's mail). Why: the Outlook study needs the structure, not the owner's content.

## D-032 File tools find and open only, until folder grants have screens (owner, 20 Dec 2026)

Choice: Milestone 2 builds `search_files`, `recent_files` and `open_file`. Copy, move and rename wait for Milestone 4, when the person can grant folders on screen. Alternatives: build them now behind a test-only grant. Why: overwriting and moving outside permitted folders are consequential (R2), and Milestone 2 has no approvals.

## D-033 Any input that is not EsyPilot's own stops automation, and the watch on input is proved while it runs (owner, 20 Dec 2026)

Choice: every key and mouse event EsyPilot sends carries its own tag in `dwExtraInfo`. While it types, presses keys or clicks, any key or button event (down or up), pointer move or wheel turn without that tag stops it at once, whether Windows marks it as hardware or as sent by a program. A heartbeat proves both low-level hooks are working: every 100 ms a pair of tagged probe events (a key release of an unassigned key, a pointer move of one pixel and back) goes through the same input queue as hardware, and both hooks must answer it, or the operation stops. Before each operation the hooks are put back in place first in the hook chain on a time-critical thread, and an answered beat is required, or nothing is typed. Typing starts only when no key or button is held, and the gate is checked through every pause, not only before each character. Test modes refuse to run without their own `ESYPILOT_DATA_DIR`, and never in the person's own folder.

Alternatives: the earlier rule, which trusted Windows' "injected" flag and counted only key and button presses (the owner's real key press and click failed to stop typing in the manual test on 20 Dec 2026); a heartbeat that only proves EsyPilot sees its own events through `SendMessage` (proves nothing about the input queue). Why: the owner's requirement that genuine input always stops automation; a person's input can reach Windows flagged as injected (touchpad, remapping and accessibility software), and Windows removes a low-level hook that answers too slowly without telling the program. What the heartbeat cannot prove: that the person's physical device reaches Windows at all. Only the manual test shows that.

## D-034 Raw Input watches the person's devices beside the hooks (owner, 20 Dec 2026)

Choice: a hidden window on the hook thread registers for Raw Input from every keyboard and mouse, in the background (`RIDEV_INPUTSINK`). Any event Windows reports from a real device stops typing, key presses and clicks, whatever its extra information says; EsyPilot's own events and other programs' come from no device. The low-level hooks stay for input from other programs, for holding back EsyPilot's own key chords and clicks, and for the heartbeat. The heartbeat's key release is now passed on through the hooks, so Raw Input answers it too, and every check needs all three answers: keyboard hook, mouse hook and Raw Input. EsyPilot also refuses to type unless Windows confirms both kinds of Raw Input are delivered to its window. Hardware key events reach Esc twice through Raw Input, injected ones (the self-test's helper) through the hook, so no press counts twice.

Alternatives: hooks only (the owner's rebuilt manual test on 20 Dec showed real key presses, clicks and moves reaching the apps but not EsyPilot's hooks, while EsyPilot's own test signals did); telling the person to quit other input software (not EsyPilot's to decide). Why: Raw Input is not part of the hooks' chain, so another program's hook cannot hide input from it unless it blocks the input entirely, and then no app gets it either. What it cannot do: prove the person's devices reach Windows (only the manual test can), or prove the mouse half of Raw Input with a test signal, because the mouse beat is still swallowed by the hook so the pointer never moves. Windows' own registration check covers the mouse.

Found on 21 Dec 2026 (input diagnostic, `hook_order_check`): on the development PC, another program's keyboard hook that swallows a key also hides it from Raw Input. "Cannot hide input" above holds for the mouse only. Touchpad events reach Raw Input without a device, so Raw Input treats them as a program's and only the hooks stop for them. Both wait for the owner's diagnostic runs.

Corrected on 21 Dec 2026 after the owner's three diagnostic runs (M2 report, fifth review): not only the touchpad. In every run the person's pointer moves and clicks reached Raw Input without a device, so for the pointer only the hooks stop automation; they did so in every attempt where the input reached Windows. The keyboard half held: with an EsyPilot box in front, Raw Input caught the person's Shift from the keyboard device while the keyboard hook missed it (D-027). No running program, Wispr Flow included, hid keys in these runs.

Measured on 21 Dec 2026 (M2 report, sixth review): Raw Input does not stand in for the mouse hook. With the mouse hook removed during typing, Raw Input received untagged pointer moves with no device and did not stop typing; the heartbeat did, within its 220 ms limit. With another program's mouse hook before EsyPilot's swallowing pointer moves, Raw Input saw them all and typing still ran to the end. What to do about that is for the owner; nothing changed.

Corrected on 25 Dec 2026 after the owner's mouse check (M2 report, sixth review): the events without a device are the built-in touchpad's after all, as Microsoft documents. The device taken for an external mouse is the touchpad itself, and no external mouse has been connected. The mouse hook missed none of the person's input in any recording; Raw Input reported the same moves, at most 85 ms later.

Changed on 25 Dec 2026 (owner: "Build the change"; M2 report, after the sixth review): a Raw Input pointer event with no device and no EsyPilot tag now stops automation, under D-033's rule. So Raw Input does stand in for the mouse hook, including when another program's mouse hook hides the movement. If the hook also sees the event, its more exact reason is the one given. Untagged key events without a device still rely on the keyboard hook.

## D-035 EsyPilot never borrows the real mouse pointer without the person's OK (owner, 21 and 25 Dec 2026)

Choice: the owner's rule is "its own pointer, keep my mouse free". Buttons, text, switches, lists and menus already work through UI Automation or messages to the control, without the pointer. The last resort, a real click for a control that offers neither, has to move the real pointer for a moment. It is now refused before anything is touched, with the reason, unless the person has allowed it. Nothing stores or gives that permission yet: only the automation test sets it, for its own window.

Alternatives: keep borrowing the pointer and put it back (what Milestone 2 did; it takes the mouse without asking); remove real clicks (some controls could then never be pressed); post click messages to the window (no pointer needed, but many modern apps ignore them, so it could look like a click and do nothing). Consequence: until the person can be asked (Milestone 4), EsyPilot cannot press a control that only a real click reaches, and says so. Open for Milestone 4: whether to ask every time or allow it per app.

## D-036 Four provider adapters (owner, 25 Dec 2026; replaces D-006)

Choice: `anthropic` (Messages), `openai` (Responses), `gemini` (Interactions) and `openai_compat` (Chat Completions, for OpenRouter, Groq, others and later llama.cpp). Alternatives: OpenAI through Chat Completions (from GPT-5.4 it has no tool calling unless reasoning is off, which the newest models refuse); Gemini through `generateContent` (supported, but legacy). Why: tool calling is what the agent lives on, and each maker now puts it in its newer interface.

## D-037 Conversations stay on the PC (owner, 25 Dec 2026)

Choice: EsyPilot sends the whole conversation each time and sets `store: false` where a provider would keep it (OpenAI, Gemini). Alternative: let the provider keep it and send only an id (less to send, but the conversation lives on their servers). Limit: a provider's own terms, such as abuse monitoring, still apply.

## D-038 Tools wait for the end of the reply (owner, 25 Dec 2026)

Choice: a tool call reaches the agent only when the whole reply has arrived and ended with the provider's own "use tools" reason. Alternative: start as soon as one call's arguments are complete (a little faster, but a refusal, a length limit or a dropped connection could follow). Consequence: a retried reply can never run a tool twice.

## D-039 `reqwest` with `rustls` and `ring` (owner, 25 Dec 2026)

Choice: 11 libraries new to the project, all already in the offline cache (corrected in step 1: the Windows program gains 31, because 20 that Tauri only lists for other systems, `reqwest` and `hyper` among them, are now built in too); certificates checked against Windows' own store, none pinned, redirects never followed. Alternatives: WinHTTP (no new libraries, more unsafe code); Anthropic's Rust SDK (beta, a download, one provider).

## D-040 No key, no adapter (owner, 25 Dec 2026)

Choice: an adapter is built only when there is a key to test it with. Others are not offered in the app and are listed as open, not passed. Order: Anthropic, OpenAI, Gemini, compatible services.

Owner, later the same day: they have a Gemini key with prepaid credits and will get an OpenAI key, to switch to when the Gemini credits run out. So the order is Gemini, then OpenAI. Anthropic, OpenRouter and Groq get no more work or tests until the owner says they have a key; the Anthropic adapter from step 4 stays in the code, unproven and not offered in the app. EsyPilot never switches provider by itself: when credits run out it says so, and the person chooses.

## D-041 A key goes in once and never comes out (owner, 25 Dec 2026)

Choice: the key is pasted into the main window, crosses to Rust in one command and is stored in Credential Manager; nothing of it comes back. (The plan first showed its last four characters; the owner then asked that keys never appear in the logs or the UI, so the window learns only that a key is saved, and since when.) Alternative: Windows' credential dialog (the key never touches our window, but it cannot explain the steps).

## D-042 EsyPilot brings a window to the front only in ways Windows permits (owner, 25 Dec 2026)

Choice: only documented ways that Windows permits; if Windows refuses, nothing is typed and the person is asked for one click. Alternatives: attaching to another program's input, invented key presses, or changing Windows' setting (all bypass a Windows protection). See the [Milestone 4 plan](../milestones/m4-plan.md#4-first-bringing-the-right-app-to-the-front).

## D-043 Each task has a limit: 300,000 tokens sent, 20,000 received, 40 steps, 10 minutes of work (owner, 25 Dec 2026)

Choice: at a limit EsyPilot stops and asks whether to go on with one more allowance. Counted in tokens, because prices change. Alternative: a lower limit (cheaper, but interrupts longer tasks).

## D-044 The model sees 20 tools (owner, 25 Dec 2026)

Choice: the 26 designed tools are merged into 20, because Google advises at most 10 to 20 at once. Alternative: all 26.

## D-045 The real mouse pointer is borrowed only after asking, every time (owner, 25 Dec 2026)

Choice: settles what D-035 left open. Alternative: remember the answer for each app (fewer questions, less control).

## D-046 Permission for an app is once, always or no, and belongs to the provider named on the card (owner, 25 Dec 2026)

Choice: the card says that text in the app's window will be sent to that provider; changing provider asks again. Alternative: one yes for all apps.

## D-047 Risky steps are approved by click or key only (owner, 25 Dec 2026)

Choice: no approval by voice until voice has proved itself. Alternative: the exact phrase on the card, spoken while the keys are held (the Milestone 0 design).

## D-048 Attachments move to Milestone 5 (owner, 25 Dec 2026)

Choice: nothing uses them before Outlook. Alternative: build them now.

## D-049 A task keeps its request, steps, approvals and timings for 30 days, and nothing else (owner, 25 Dec 2026)

Choice: no window text and no conversation on disk. Alternative: whole conversations now, for the history page of Milestone 6.

## D-050 UI Automation's "set focus" is used only in the window already in front (owner, 29 Dec 2026)

Choice: EsyPilot first asks Windows to bring the window forward. Only if it is in front does EsyPilot move the focus to the field. If Windows refuses, nothing is typed, no key is pressed and no focus is moved. Reason: "set focus" brought a window forward after Windows had refused, which D-042 rules out. Consequence: "Bring forward" may be needed a little more often. Alternative: keep setting the focus first, as Milestone 2 did.

## D-051 Opening an app or bringing it forward needs no permission card (29 Dec 2026)

Choice: the card for an app appears before its window is read or used. Opening it or bringing it forward sends nothing from the window to the provider, so neither asks. Only installed apps found by `find_apps` can be opened, and never those on the never list. This is narrower than the plan's "using an app for the first time". Alternative: ask before opening too, which would mean a card for "Open Excel".

## D-052 Browsers and Windows Settings can be opened, not operated (29 Dec 2026)

Choice: they may be opened and brought forward; their windows are not read or used. Browsers follow from D-017. Windows Settings can weaken the PC's protection.

## D-053 The model says beforehand what will show that a press worked (29 Dec 2026)

Choice: pressing a button, choosing from a menu and clicking need an `expect`: a text that will appear, "window opens" or "window closes". It counts only if it was not there before and appears within 3 seconds. Otherwise the step is "not confirmed" and the task cannot end as done on it. Alternative: take the app's silence as success.

## D-054 The model uses only ids EsyPilot gave out (29 Dec 2026)

Choice: windows, controls, apps and files have ids such as w1, 3e12, a1 and f1. A control's id is valid only for the latest look at its window. A path or program name written by the model is refused, except a folder to search, which is checked against a list of system folders and then asks the person.

## D-055 One paid test mode may read the person's saved key (29 Dec 2026)

Choice: a run with its own data folder cannot see the person's keys. `--gemini-tasks` is the one exception: it reads the key, never changes or shows it, and searches its own files for it afterwards. It needs an amount in dollars, at most 5, and uses only its own test windows and folder. Alternative: asking the owner to save the key a second time for tests.

## D-056 A new text named after a press can confirm it (30 Dec 2026)

Problem: D-053 makes the model say beforehand what will appear. It cannot know every app's words: it expected "Sent" where the app wrote "Pressed Send", and a task that had worked was reported as failed.

Choice: if something else new appeared, the model may name one of those texts when it finishes. EsyPilot accepts it only if that whole text really was new after the press, and shows it to the person: "The app then showed: Pressed Send". Limit: the model decides that the text means success, so an error message could be named by mistake. The person sees the words and can judge. Alternative: keep reporting such tasks as failed.

## D-057 Tasks use `low` reasoning on 3.8 Flash (30 Dec 2026)

Choice: `low` did the 12 test tasks and the 10 hidden-instruction cases as well as `medium`, about 30% cheaper and 40% faster. It mentions planted texts to the person less often. Step 7, which first starts tasks from the app, sets it and looks at it again with real apps. Which settings other models accept is checked before they are used for tasks.

## D-058 How the panel and its cards behave (owner, 30 Dec 2026)

Choice, approved with the step 5 designs:

1. The highlighted button on a permission card is "For this task", not "Always".
2. A card never takes the keyboard by itself, because an Enter meant for another app could then approve it. Tapping the shortcut moves the keyboard into the panel, first to the card and not to its approve button.
3. The panel is as tall as its content, at most 560 px. Before, it was always 440.
4. After a lost connection, a refused key or used-up credits, the request goes back in the text field.

Added while building: a card ignores clicks on its buttons for its first half second, so that a click already on its way cannot answer it. Limit: a person who does not see the card is not called in any other way; the task waits.

## D-059 Excel cells are filled through Excel's own sheet object (30 Dec 2026)

Problem: Excel accepts a text for a cell through UI Automation and shows it, but never enters it in the sheet. Totals stay as they were, and EsyPilot reported success.

Choice: for a cell in Excel, EsyPilot uses the object Excel offers for its own grid, sets that one cell and reads it back. It uses nothing else of that object: no macros, no other files. Setting Excel's formula bar is refused, because Excel ignores it. Entering a formula always asks, because a formula can fetch something from elsewhere. Alternative: typing into Excel with the keyboard, which needs Excel in front and stops when the person touches anything.

## D-060 Opening an app the person did not name asks every time (owner, 30 Dec 2026)

Problem: under D-051 the model could open any installed app without a question, and in a paid test it opened Notepad by itself.

Choice: an app opens without a card only if its whole name, with or without its maker, is in the request or in an answer the person typed. A sentence that also holds a word such as "not" or "without" names nothing. Reading or using the app keeps its own card. Limits: an everyday word that is also an app's name ("replace the word") counts as naming it; a file the person asked for still opens in its usual app. Alternative: ask before every app, also for "Open Excel".

## D-061 Voice in (30 Dec 2026)

Choice, in three parts:

1. **Libraries and files.** `whisper-rs` 0.16 and `cpal` 0.18, as in EsyType, with 25 lockfile entries. The models are Whisper Base English Q5_1 (SHA-256 `4baf70dd...0e2fdd2f`) and Silero 6.2.0 (`2aa269b7...f7fb6987`), in a `models` folder beside the program. EsyPilot's code is its own: nothing is shared with EsyType and no other dictation app is looked for.
2. **The short window.** Whisper gets a window as long as the speech plus 256 frames instead of the full 30 s. If the text repeats itself, the full window is used. Alternative: always the full window, almost five times slower for a short request (median 1.74 s against 0.36 s).
3. **The microphone opens when the shortcut goes down,** not 0.3 s later when the press turns out to be a hold; otherwise the first word is lost. The panel shows "Listening" from the first sound that arrives. A tap opens the microphone for a moment too, and what it recorded is dropped. Alternative: open it only after 0.3 s and ask the person to wait for "Listening".

D-060 counts a spoken request or answer like a typed one.

## D-062 Spoken replies, and actions that wait for the agent cursor

Choice, spoken replies: Windows' `SpeechSynthesizer` makes the sound (a British voice, else Windows' own choice) and `waveOut` plays it. Only a question, a card, a pause that needs the person, the end of a task and a problem with a recording are said, one sentence each; longer ones are replaced by a fixed sentence that points to the panel. A step that could not be confirmed is never announced as done. Nothing is said while the microphone is open, and what was missed is not said later. Alternatives: `PlaySound`, which was tried first and could not be cut off from another thread; keeping the speaker open between replies, which starts sooner but keeps Windows from going to sleep. Trade-off: a reply starts about 0.2 s after it appears on screen.

Choice, agent cursor: an action is announced, the cursor glides to its control, and only then is the action carried out, at most half a second later. Reading does not wait. Everything that has to hold for the action (the window in front, the focus, an approval that still matches the window) is checked again after the cursor has arrived, so the wait opens no gap; in a menu the later look compares what is typed in the window, because opening a menu changes the state of its own items. A stop while the cursor is on its way means nothing is done. If the person moves the mouse or presses a key meanwhile, typing, keys and clicks wait until they have been still for as long as the cursor takes, and give up after 3 s; once EsyPilot types or clicks, any input stops it as before (D-033). Alternative: moving the cursor beside the action, which is faster but shows a control after it was already used. Trade-off: up to half a second more per step.

## D-063 The graphics chip keeps drawing the windows

Settles D-029. Choice: leave WebView2's drawing on the graphics chip. Measured on 30 December 2026, three runs each way: without it EsyPilot uses 42 MB less at rest and 68 MB less with a task in the panel, and the panel stays at 60 pictures per second, but scrolling the main window falls from 60 to 30 and its CPU use rises from 3.5% to 14%. Both windows share one setting, so Dodo's window cannot have it alone without a second browser process. Not measured on battery. It is one line to change; look again when the main window is reworked in Milestone 6.

## D-064 Email through Gmail instead of Outlook (owner, 30 Dec 2026)

Choice: Milestone 5 connects to a Gmail account through Google's official services, with the sign-in on Google's page. Outlook is on hold, and the read-only Outlook check of Milestone 2 (step 10) is no longer needed. Alternatives: new Outlook through UI Automation (D-016), which has no other way in and was never tested; the Gmail website, ruled out by D-017. Trade-off: before customers can use one shared connection, Google has to review EsyPilot.

## D-071 How the Gmail screens behave (owner, 30 Dec 2026)

Approved with the 28 boards on the canvas page "Gmail". While an email is on show, the finished steps fold into one line, so the email gets the room. "Send it", said aloud, sends nothing: the card answers that a click is needed, and anything else said there counts as a wish to change the email. Once the email is with Google there is no Stop button, only the sentence that it can't be stopped. A draft that was changed in Gmail and now holds something the card can't show is not sent; EsyPilot offers to open Gmail. Disconnect keeps the two codes from Google on this PC, so that signing in again needs no new ones.

## D-072 Gmail through Google's own server for AI programs (owner, 30 Dec 2026)

From 1 February 2027 Google's terms require a program driven by an AI model to use Google's own server for such programs, not the Gmail service directly. The mail and contacts parts were rewritten for that server. It changes D-065: saved contacts only, and the narrower permissions `gmail.send` and `gmail.drafts.create`, with which EsyPilot can read nothing in the mailbox, not even its own drafts. If Google's sign-in refuses these in the first real test, `gmail.compose` takes their place. One rule of D-071 is no longer needed (a draft changed in Gmail). The screen for Google's own question (canvas boards 29 and 30) was approved by the owner on 31 December 2026: Google's words and choices as they come, "Allow once" first, and "always allow" never replaces the click on Send. Reasons, effects and alternatives: Milestone 5 plan, section 12.
