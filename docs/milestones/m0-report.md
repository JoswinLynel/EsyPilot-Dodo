# Milestone 0 report: discovery and architecture

Date: 19 December 2026. Scope: inspection, research and planning only. **No application code was written**, as the brief asked.

## 1. What was done

1. Inspected the development PC: toolchain, hardware, audio devices, WebView2, Office and Outlook, browsers, voices, disk space.
2. Read EsyType's code and benchmarks for proven engineering on this PC (hooks, UI Automation, speech, overlay windows, installer lessons). Nothing was copied yet.
3. Loaded and applied the three design skills: EsyAI house design, Apple design guidelines, unslop (audit and direction only, no edits, no image generation).
4. Checked the risky assumptions against current sources: new Outlook automation, Chrome's DevTools restriction, Anthropic tool streaming.
5. Wrote the architecture and plan in this repository.

## 2. The development PC

| Item | Found | What it means |
|---|---|---|
| Windows | 11 Home, build 26300, 64-bit | UI Automation, WinRT OCR and speech available |
| CPU / RAM / GPU | i5-11320H, 4 cores and 8 threads, 15.8 GB, Intel Iris Xe only | CPU-only speech; WebView memory matters |
| Disk | C: 14.6 GB free, D: 257.7 GB free | Builds, caches and models on D: |
| Rust | 1.100.0 (MSVC) at `D:\AI Projects\Tools\rust` | Ready |
| Node / npm | 24.22.3 / 11.19.1 | Ready |
| Build tools | VS Build Tools 2022 (MSVC, Windows SDK 10.0.26100, CMake), libclang set | Ready for whisper.cpp |
| Git / GitHub CLI | 2.53 / gh 2.106 at `D:\AI Projects\Tools\gh` | Ready |
| WebView2 | 159.0.4402.55 | Ready |
| Microphone / speaker | Intel Smart Sound microphone array / Senary Audio speakers | Push to talk works with the built-in array (EsyType) |
| Voices | George, Hazel, Susan (en-GB); Heera, Ravi (en-IN); David, Mark, Zira (en-US) | British voice available without download |
| Office | Home and Student 2021: Word and Excel, with COM | Excel and Word automation through their object models is possible |
| **Outlook** | **New Outlook only** (Store app 1.2026.1103.200); **no classic Outlook, no Outlook COM** | The Outlook test must use UI Automation (or Graph); see below |
| Browsers | Chrome and Edge | Chrome 136+ refuses DevTools control of the normal profile |

## 3. What EsyType already proves (to reuse by copying, not linking)

| Need | EsyType source | Lesson |
|---|---|---|
| Push to talk on a single key | `keyhook.rs` | Hook does no work itself; key repeats count once |
| UI Automation with timeouts | `caret.rs` | `IUIAutomation2` connection and transaction timeouts |
| Capture, trimming, Whisper | `audio.rs`, `stt.rs` | MSVC optimisation flags; static runtime; 4 threads beat 7 under load |
| Model download | `models.rs` | Only the chosen model; SHA-256 checked |
| Overlay window | `main.rs` (pill) | Transparent, not focusable, `WS_EX_NOACTIVATE` |
| Responsiveness | `main.rs` | Opt out of Windows 11 power throttling (2.5 to 3.4 s delay otherwise) |
| Sounds | `sound.rs` | One output stream kept open, paused between sounds |
| Backups | `backup.rs` | `VACUUM INTO` |
| Testing | `bench/e2e` | Fixture windows, process-based targeting, never the owner's apps |

## 4. Where the brief is weak, and what I recommend

Listed plainly, as asked.

1. **Outlook COM is assumed to be an option. It is not on this PC.** Only new Outlook is installed, and it has no object model or VBA. The first acceptance test therefore rides on UI Automation over a web-based app, the hardest target. Recommendation: a read-only spike in Milestone 2, not Milestone 5; Graph as the fallback where the account allows it.
2. **The 0.5 to 2 s speech target is not met by the recommended model on this PC.** Base takes 2.3 to 2.6 s even for short commands, because Whisper processes a 30 s window. Recommendation: Base with honest figures, then the shortened window with a repetition guard (Milestone 4); Tiny for speed.
3. **"Streaming speech input" does not suit Whisper** on a four-core laptop that is also running the apps being automated. Recommendation: transcribe on release.
4. **Two different floating assistants.** The master prompt's arrow and the Dodo brief's character. Recommendation: Dodo is the companion; the arrow becomes the secondary cursor and the fallback capsule (D-014).
5. **A countdown that proceeds by itself is not consent.** The Freefall reference shows one. Recommendation: countdowns only for reversible steps, off by default; consequential steps always need an explicit yes (D-012).
6. **Generic tools could bypass "ask before sending".** `invoke_control` can press Send; Enter sends in chat apps. Recommendation: classify the concrete action on its target, with adapter overrides and sensitive-app defaults.
7. **Prompt injection is not mentioned.** An agent that reads email and can send email is exposed to instructions hidden in that email. This is the most serious security risk in the product. Controls are in the [security model](../architecture/security-model.md#3-threats-and-controls).
8. **The interview workflow needs web mail and websites.** Chrome blocks DevTools on the normal profile and UI Automation over websites is fragile. Recommendation: a document-only version in a new Milestone 6.5; web access later through an extension or mail APIs.
9. **Inbox intelligence through the Outlook window is not realistic** (scrolling a web view to read many messages). It needs Graph or a mail API.
10. **Dodo's customisation is mostly an art problem.** Each accessory on each frame of each animation, each colourway. Recommendation: layered packs and a reduced first set; decide who makes the art before Milestone 4.
11. **Payments with confirmation are in scope.** Recommendation: exclude from the first release (D-018).
12. **Some listed tools are not model tools.** `create_task`, `update_task`, `cancel_task` belong to the task manager; verification is part of every tool's result so it cannot be skipped.
13. **Tauri is right, but not for the cursor.** A WebView overlay is the wrong tool for a cursor; a native window costs almost nothing (D-003).
14. **Shortcut collision.** EsyType owns Ctrl+Space and the single-key options; the Freefall reference uses Control-Space. Recommendation: Ctrl+Alt+Space (D-013).

## 5. Decisions for the owner

| # | Decision | Recommendation |
|---|---|---|
| 1 | Roles of Dodo and the arrow (D-014) | Dodo is the companion; the arrow is the cursor and the capsule |
| 2 | Colour and Dodo's body (D-015) | House chrome; sage only for the arrow, Dodo and icon; Dodo in warm stone with a sage scarf, sage body as a colourway |
| 3 | Dodo's art and customisation (D-011) | Choose who makes the animations (illustrator or 3D artist, or a Blender rig); accept the reduced first customisation |
| 4 | Default shortcut (D-013) | Hold Ctrl+Alt+Space to talk, tap to type |
| 5 | Outlook (D-016) | Tell me which account is in new Outlook (Microsoft 365, Outlook.com, Gmail or IMAP); provide a test mailbox and two test contacts called Cecilia |
| 6 | Payments (D-018) | Not in the first release |
| 7 | Stage sentence | "Ask once. See every step." |
| 8 | Roadmap changes | Outlook spike in Milestone 2; new Milestone 6.5 for document workflows |

## 6. Tests performed in this milestone

Only inspection; no product code exists to test.

| Check | Result |
|---|---|
| Toolchain versions (Rust, Node, npm, git, gh, CMake, libclang) | Present and as recorded above |
| Hardware, disk, audio endpoints, WebView2, voices | Recorded above |
| Office and Outlook detection (App Paths, Click-to-Run, Store packages, COM classes) | Excel and Word COM present; Outlook COM absent; new Outlook present |
| GitHub repository | Reachable; public; one initial commit on `main` |
| Performance measurements | None new. Speech figures are EsyType's from the same PC (17 to 21 November 2026) |

## 7. Unresolved

- Whether new Outlook exposes the compose window well enough (Milestone 2 spike).
- Real memory and CPU of three windows plus Whisper on this PC (Milestone 1).
- Provider details to confirm against current documentation before Milestone 3 code.
- Who produces Dodo's art.

## 8. Next

Recommended: **Milestone 1, desktop foundation**, as scoped in the [roadmap](roadmap.md#milestone-1-desktop-foundation), after the owner approves this plan and answers the decisions above. Decisions 3 and 5 can wait until Milestones 4 and 2; the others shape Milestone 1.

## 9. Documents

| Document | Purpose |
|---|---|
| [Product requirements](../product/requirements.md) | What the first release does, targets, acceptance tests |
| [Architecture overview](../architecture/overview.md) | Process and windows, layers, component and data-flow diagrams, task lifecycle, storage, structure |
| [Agent and tools](../architecture/agent-and-tools.md) | The loop, typed tool contract, risk on the concrete action, approvals |
| [Windows automation](../architecture/windows-automation.md) | Tiers, UI Automation rules, verification, limits, safe testing |
| [Model gateway](../architecture/model-gateway.md) | Provider interface, capability detection, keys, retries, caching |
| [Speech and voice](../architecture/speech-and-voice.md) | Push to talk, Whisper, latency, Windows voices |
| [Dodo and overlays](../architecture/dodo-and-overlays.md) | Dodo window, panel, rendering, state machine, packs, cursor |
| [Security model](../architecture/security-model.md) | Boundaries, threats, risk classes, permissions, records |
| [Outlook acceptance test](../architecture/outlook-acceptance-test.md) | Backends, flow, failures, spike questions |
| [Design direction](../design/direction.md) | Reference audit, direction, house kit, colour, Dodo, cursor states |
| [Decision log](../decisions/README.md) | D-001 to D-019 |
| [Roadmap](roadmap.md) | Milestones with exit criteria |
| [Risk register](../risk-register.md) | R-01 to R-20 |
| [Testing strategy](../testing/strategy.md) | Levels, safety rules, safety tests, performance |
