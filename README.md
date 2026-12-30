# EsyPilot-Dodo

EsyPilot is a voice-first assistant for Windows that carries out desktop tasks you ask for, shows every step while it works, and asks before anything that cannot be undone. Dodo is its desktop companion: a small animated character that you talk to, and the face of the agent.

An EsyAI product. Separate from EsyType.

## Status

**Milestone 3 (cloud AI foundation): approved on 25 December 2026 with Google Gemini only.** OpenAI follows when the owner has a key, and other items are open (see the report). EsyPilot can operate Windows apps (Milestone 2) and talk to Gemini, and on the `milestone-4` branch it carries out typed and spoken tasks, which is still being tested.

| Milestone | State |
|---|---|
| 0 Discovery and architecture | Approved |
| 1 Desktop foundation | Approved; manual checks for Esc twice and the shortcut open |
| 2 Windows automation foundation | Approved; Outlook spike and other items open |
| 3 Cloud AI foundation | Approved with Gemini only; OpenAI and other items open |
| 4 The assistant | Built and tested; waits for the owner's voice tries and approval |
| 5 to 9 | Not started |

## Read this first

- [Milestone 4 plan](docs/milestones/m4-plan.md): how EsyPilot will carry out tasks, what it asks first, what is sent to Gemini and what a task may cost.
- [Milestone 4 report](docs/milestones/m4-report.md): test results, failures included, measurements and what is still open.
- [Milestone 3 report](docs/milestones/m3-report.md): the Gemini connection, its test results and measurements, and what is still open.
- [Milestone 2 report](docs/milestones/m2-report.md): the automation engine, its reviews and test results, and what is still open.
- [Milestone 1 report](docs/milestones/m1-report.md): what was built, the test results and measurements, and what is still open.
- [Milestone 0 report](docs/milestones/m0-report.md): what was inspected, what was found, and the decisions that need the owner.
- [Product requirements](docs/product/requirements.md)
- [Architecture overview](docs/architecture/overview.md)
- [All documents](docs/README.md)

## Planned stack

Tauri 2, React and TypeScript for the windows; Rust for everything that touches the system: the agent, Windows UI Automation, speech, storage and credentials. Cloud models first (bring your own key), local and hybrid modes later. Details in [the architecture overview](docs/architecture/overview.md).
