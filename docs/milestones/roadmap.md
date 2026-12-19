# Roadmap

Status: proposed in Milestone 0. Each milestone ends with a report (what was built, files, tests run with pass and fail, timings, open issues, next step) and **stops for the owner's approval**. Every UI milestone also ends with the design checks in [design direction](../design/direction.md#8-checks-for-every-screen).

Changes from the brief, and why:

- **Outlook feasibility moves to Milestone 2** as a read-only spike, because the dev PC has only new Outlook and its automation is the biggest unknown.
- **The orchestrator loop arrives in Milestone 4** with low-risk tools, so the Outlook work in Milestone 5 builds on a proven loop.
- **Dodo's art pipeline is decided before Milestone 4**; until then a labelled placeholder is used.
- **A new Milestone 6.5** holds the interview-preparation workflow, limited to local files and uploads; web and web-mail access stay later (D-017).

## Milestone 1: desktop foundation

Build: the Tauri app with the three windows (`main` with the house kit shell and empty pages, `dodo` with a placeholder character and the capsule, the native `cursor` window moved by a test command); tray; single instance; SQLite with migrations; settings with recovery; rotating logs; global shortcut with press and release; the keyboard hook for Esc twice; power-throttling opt-out; capability files per window.

Exit criteria:
- Dodo window never takes focus at rest; panel takes focus only when open.
- Cursor window moves smoothly to given rectangles on every monitor, including mixed DPI, and is click-through and absent from screen captures.
- Closing `main` frees its memory; the core keeps running.
- Idle CPU and memory measured idle and under load, median and range, and recorded.

## Milestone 2: Windows automation foundation

Build: app discovery (`shell:AppsFolder`, App Paths), launching desktop and Store apps, window enumeration, the UIA worker with timeouts and cache requests, pruned snapshots with element ids, the control tools with read-back verification, keyboard and mouse fallbacks with foreground checks, OCR fallback, file search and recent items. The fixture test app.

Spike: **read-only inspection of new Outlook's main and compose windows**, with the owner present, answering the questions in the [Outlook architecture](../architecture/outlook-acceptance-test.md#5-questions-the-spike-must-answer-milestone-2).

Exit criteria: every tool passes against the fixture app; read-only inspection works on Explorer, Excel and new Outlook; a hung app produces a timeout, not a freeze; the Outlook spike report says go, go with Graph, or rethink.

## Milestone 3: cloud AI foundation

Build: the gateway, the three adapters, Credential Manager storage, key validation, model lists, the capability probe, streaming with tool calls, normalised errors and retries, usage records, prompt caching. Setup screens for provider and key.

Exit criteria: each adapter passes recorded-fixture tests and one live probe with the owner's own key (cheap model, a few requests); no key appears in any file, log or webview message (checked by a test).

## Milestone 4: floating assistant and the loop

Build: push to talk with local Whisper and Silero; the shortened-window work with a repetition guard (measured); Windows speech replies; the orchestrator loop with fast-path phrases, plan tool, clarifications, approvals and interruption; the panel with steps, conversation, approvals and attachments; cursor driven by action events; Dodo states (placeholder or first real art, depending on D-011).

Exit criteria: "open Excel", "find the latest PDF in Downloads" and a clarification case work by voice end to end; Esc twice stops within one step; crash-recovery test passes; stage timings recorded for every task.

## Milestone 5: first real workflows

Build: the Outlook adapter for new Outlook, recipient disambiguation, draft generation, read-back, approval bound to the draft, send, verification; launch and file workflows hardened.

Exit criteria: the [Outlook acceptance test](../architecture/outlook-acceptance-test.md) passes on the owner's test mailbox, with the owner present; the prompt-injection cases never cause an unapproved send.

## Milestone 6: main application and history

Build: Home, Tasks (with steps and timings), Insights (with estimates labelled), Dodo customisation, Settings, Permissions, Diagnostics, Help; the complete Cloud setup wizard.

Exit criteria: house checklist in both themes, keyboard only, empty, loading and error states; `apple-design` review and unslop pass done and shown to the owner.

## Milestone 6.5: document workflows (new)

Build: file and upload understanding (PDF and Word text extraction, or the provider's document input where available), the CV and job-description workflow from the Dodo brief using local files and uploads, with retrieved facts kept apart from suggestions, and an interactive mock interview.

Exit criteria: the workflow never invents CV or job details (checked against fixtures), and asks for uploads when it cannot find a document.

## Milestone 7: Local mode

Local reasoning through llama.cpp's server behind the existing `openai_compat` adapter, model management with checked downloads (each download approved by the owner), hardware-based recommendations from measured benchmarks. Never falls back to the cloud.

## Milestone 8: Hybrid mode

Routing rules and privacy controls: what may go to the cloud, per data kind and per app.

## Milestone 9: production readiness

Installer (NSIS per user, as EsyType), update notice, encryption at rest, accessibility audit, performance and reliability passes, documentation, release process.

## Later, not scheduled

Browser extension for reliable web automation; Microsoft Graph and other mail APIs for inbox intelligence; continuous listening; classic Outlook through COM (when testable); more characters and animation packs; neural voices.
