# Decision log

Each decision: status, the choice, the alternatives considered, and why. "Owner" means the decision changes product behaviour, privacy or design and waits for the owner. All are from Milestone 0, 19 December 2026.

| ID | Decision | Status |
|---|---|---|
| D-001 | One Rust core process; windows are views | Proposed |
| D-002 | Keep Tauri 2, React, TypeScript and Rust | Proposed |
| D-003 | The secondary cursor is a native window | Proposed |
| D-004 | UI Automation through the `windows` crate | Proposed |
| D-005 | App adapters plus generic tools; elements by id | Proposed |
| D-006 | Three provider adapters | Proposed |
| D-007 | Keys in Credential Manager through `windows` | Proposed |
| D-008 | SQLite in Rust only | Proposed |
| D-009 | Local Whisper, batch on release, Base default | Proposed |
| D-010 | Windows OneCore voices for speech | Proposed |
| D-011 | Dodo as sprite packs; reduced first customisation; art pipeline | **Owner** |
| D-012 | Approvals bound to the payload; no auto-proceed on consequential steps | Proposed |
| D-013 | Default shortcut Ctrl+Alt+Space | **Owner** |
| D-014 | Dodo is the companion; the arrow is the cursor and the fallback capsule | **Owner** |
| D-015 | House chrome; sage green only for EsyPilot's identity | **Owner** |
| D-016 | Outlook: new Outlook through UI Automation first | **Owner** (account type, test mailbox) |
| D-017 | No browser or web-mail automation in the first release | Proposed |
| D-018 | No payments or purchases in the first release | **Owner** |
| D-019 | Locations | Proposed |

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
