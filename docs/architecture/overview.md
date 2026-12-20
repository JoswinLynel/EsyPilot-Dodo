# Architecture overview

Status: proposed in Milestone 0, 19 December 2026. Nothing here is built yet.

## 1. Shape of the system

One process, `esypilot.exe`. A Rust core owns all behaviour; the windows are views.

- **The Rust core** holds the agent orchestrator, task manager, model gateway, Windows execution engine, permission layer, speech, storage, credentials, global shortcuts, keyboard hook and tray icon. It keeps running when every window is closed.
- **Three windows**, each replaceable without touching the agent:
  - `main`: the control centre (WebView2, React). Closing it frees its memory; the agent carries on.
  - `dodo`: Dodo and the conversation panel (a small transparent WebView2 window, always on top, not in the taskbar).
  - `cursor`: the secondary cursor, a **native layered Win32 window drawn by Rust**, not a WebView. It is tiny, click-through, never takes focus, and costs almost nothing. See [decision D-003](../decisions/README.md#d-003-the-secondary-cursor-is-a-native-window).
- **When Dodo is off**, the `dodo` window shows the compact capsule instead (the owner's arrow plus status), so there is always a visible assistant and listening indicator.

If a WebView crashes (WebView2 reports `ProcessFailed`), Rust recreates the window and the agent is unaffected. The character never executes anything.

## 2. Layers

```mermaid
flowchart TB
  subgraph Views["Views (WebView2 + React, and one native window)"]
    MAIN[main window<br/>Home, Tasks, Insights, Settings, Help, Setup]
    DODO[dodo window<br/>character, panel, approvals]
    CUR[cursor window<br/>native, Rust-drawn]
  end

  subgraph Core["Rust core"]
    CMD[Tauri commands + event bus]
    ORCH[Agent orchestrator]
    TASK[Task manager<br/>state machine, recovery]
    PERM[Permission and safety layer<br/>risk classes, approvals, audit]
    GW[Model gateway<br/>Anthropic, OpenAI-compatible, Gemini]
    EXE[Windows execution engine<br/>apps, windows, UIA, input, files, adapters]
    VOICE[Speech<br/>capture, VAD, Whisper, Windows TTS]
    STORE[Persistence<br/>SQLite, settings, logs]
    SEC[Credentials<br/>Windows Credential Manager]
    HOOK[Shortcuts and keyboard hook<br/>push to talk, Esc Esc]
  end

  MAIN & DODO <--> CMD
  CMD --> ORCH
  HOOK --> VOICE --> ORCH
  ORCH <--> GW
  GW --> SEC
  ORCH --> PERM --> EXE
  ORCH <--> TASK --> STORE
  PERM --> STORE
  EXE -- "action events (rect, result)" --> CUR
  ORCH -- "state events" --> CMD
```

| Layer | Owns | Never does |
|---|---|---|
| Views | Rendering, input, animation | Hold keys, call providers, touch the OS |
| Orchestrator | The plan-act-verify loop, clarifications, interruption | Execute OS actions directly |
| Task manager | Task and step state, persistence of every transition, crash recovery | Decide what to do next |
| Model gateway | Provider adapters, streaming, tool-call parsing, retries of model calls, usage | Know about Windows |
| Permission layer | Classifying each concrete action, approvals, audit log | Let a model or retrieved content grant permission |
| Execution engine | Typed tools, UI Automation, input, files, app adapters, verification | Talk to a model |
| Speech | Microphone, voice activity detection, transcription, spoken replies | Send audio off the PC (first release) |
| Persistence | SQLite, settings file, rotating logs | Store secrets |

## 3. A request, end to end

```mermaid
sequenceDiagram
  participant P as Person
  participant H as Hook/shortcut
  participant V as Speech
  participant O as Orchestrator
  participant G as Gateway
  participant S as Permission layer
  participant E as Execution engine
  participant C as Cursor
  participant D as Dodo panel

  P->>H: holds shortcut, speaks, releases
  H->>V: start / stop
  V->>O: transcript (local Whisper)
  O->>D: state: thinking, plan
  O->>G: conversation + tool definitions (streamed)
  G-->>O: tool call: launch_application("Outlook")
  O->>S: classify(action)
  S-->>O: R1 reversible: allowed
  O->>E: execute
  E->>C: move to target, then result
  E-->>O: result + verification
  O->>G: tool result
  G-->>O: tool call: outlook.send(draft)
  O->>S: classify(action)
  S-->>D: approval card (exact recipients, subject, body)
  P->>D: Send
  D->>S: approval bound to the draft's hash
  S->>E: execute send
  E-->>O: outcome + verification
  O->>D: done, spoken summary
```

Simple control phrases ("stop", "cancel", "pause", "open Excel") are matched locally before any model call, so they act in milliseconds and work offline.

## 4. Task lifecycle

```mermaid
stateDiagram-v2
  [*] --> Created
  Created --> Understanding
  Understanding --> Planning
  Understanding --> AwaitingClarification
  Planning --> Executing
  AwaitingClarification --> Planning: answered
  Executing --> AwaitingApproval: consequential step
  AwaitingApproval --> Executing: approved
  AwaitingApproval --> Cancelled: declined
  Executing --> AwaitingClarification
  Executing --> Verifying
  Verifying --> Executing: next step
  Verifying --> Completed
  Verifying --> Failed
  Executing --> Paused
  Paused --> Executing
  Executing --> Cancelled
  Executing --> Interrupted: crash or restart mid-action
  Interrupted --> [*]: shown as "outcome unknown"
  Completed --> [*]
  Failed --> [*]
  Cancelled --> [*]
```

Every transition is written to SQLite before the next action starts. A consequential action is recorded as `attempting` before it runs; after a crash, a step left in `attempting` makes the task `Interrupted`, and it is never retried automatically (no duplicate emails).

## 5. Threads and runtime

- Tauri's async runtime (tokio) runs the orchestrator, gateway streams and commands.
- UI Automation and COM run on **dedicated worker threads** in the multithreaded apartment, never on a window thread. Every call has a timeout; a hung target application cannot freeze EsyPilot.
- The keyboard hook has its own thread with a message loop and does no work inside the hook (EsyType's `keyhook.rs` pattern).
- Speech runs on its own thread at lowered priority, as EsyType does.
- The process opts out of Windows 11 power throttling (EsyType found idle throttling delayed recording start by 2.5 to 3.4 s).

## 6. Views and the event bus

Views receive typed events (`assistant://state`, `task://updated`, `task://step`, `approval://request`, `voice://level`) and call a small set of commands. Each window gets its own Tauri capability file: the `dodo` window can send messages, answer approvals and attach files; only `main` can change settings; neither can reach the file system, shell or network plugins (none are installed). Content Security Policy forbids remote content in all webviews.

## 7. Persistence

SQLite through `rusqlite` (bundled), used only from Rust. Schema migrations by `PRAGMA user_version`, as in EsyType.

| Table | Holds |
|---|---|
| `settings` | Key-value settings (no secrets) |
| `conversations`, `messages` | Conversation history (can be turned off or trimmed) |
| `tasks` | Goal, state, outcome, timestamps |
| `task_steps` | Tool, redacted input and output, risk class, status, verification, duration |
| `approvals` | What was shown, the payload hash, decision, time, how (click or voice) |
| `audit_log` | Append-only record of every executed action |
| `timings` | Stage timings per task |
| `usage` | Tokens per provider, model and day |
| `providers` | Provider, base URL, model, detected capabilities (never keys) |
| `permissions` | Per-app and per-folder grants |

Data folder: `%LOCALAPPDATA%\EsyAI\EsyPilot`. Speech models in a folder the person chooses (D: on the development PC). Backups by `VACUUM INTO`, as EsyType does.

## 8. Technology and versions

Pinned to what EsyType already runs on this PC, so the toolchain is proven: Tauri 2.12, React 19.3, Vite 8.3, TypeScript 5.9, `windows` 0.62, `rusqlite` 0.43, `whisper-rs` 0.16, `cpal` 0.18, `reqwest` 0.13.

New dependencies proposed, each for a reason:

| Crate | Why |
|---|---|
| `schemars` | One source of truth for tool contracts: Rust types generate the JSON Schema every provider needs |
| `tracing` (+ `tracing-subscriber`, `tracing-appender`) | Structured logs and stage timings from spans; rotating files |
| `tokio` features beyond Tauri's | Only if streaming needs them |

Deliberately not added: a UI Automation wrapper crate (EsyType already drives UIA through `windows`), a keyring crate (`CredWriteW`/`CredReadW` are in `windows`), an SSE crate (the parser is a few dozen lines), `tauri-plugin-sql` (it would expose SQL to the webviews), any animation engine (see [Dodo and overlays](dodo-and-overlays.md#3-rendering)).

## 9. Project structure (created in Milestone 1)

```
EsyPilot-Dodo/
  src/                      React views
    windows/main/  windows/dodo/
    components/  features/  state/  styles/ (EsyPilot's own look, D-026)  types/
  src-tauri/src/
    main.rs                 setup, windows, tray
    commands/               Tauri commands per area
    agent/                  orchestrator, fast-path phrases, prompts
    tasks/                  state machine, recovery
    providers/              gateway, anthropic, openai_compat, gemini, sse
    automation/             tools, uia, input, apps, windows, files, verify
    automation/adapters/    outlook_new, excel, explorer
    overlay/                native cursor window
    audio/                  capture, vad, stt, tts
    security/               credentials, permissions, risk, audit
    storage/                db, migrations, settings
  src-tauri/capabilities/   one file per window
  characters/dodo/          character pack (sprites + pack.json)
  docs/                     product, architecture, design, decisions, milestones, testing
  tests/                    fixture app and end-to-end scripts
```

Adapted from the brief: `windows/` and `automation/` are one area, because splitting Win32 calls from the tools that use them would add a layer with no second user.
