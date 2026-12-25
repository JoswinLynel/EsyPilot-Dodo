# EsyPilot-Dodo

EsyPilot is a voice-first assistant for Windows that carries out desktop tasks you ask for, shows every step while it works, and asks before anything that cannot be undone. Dodo is its desktop companion: a small animated character that you talk to, and the face of the agent.

An EsyAI product. Separate from EsyType.

## Status

**Milestone 2 (Windows automation foundation): approved on 25 December 2026**, with the Outlook spike (step 10) still to do and other items open (see the report). The engine that reads and operates Windows apps is built and tested, but EsyPilot cannot do tasks yet: Milestone 3 connects the AI provider, and tasks follow in Milestone 4.

| Milestone | State |
|---|---|
| 0 Discovery and architecture | Approved |
| 1 Desktop foundation | Approved; manual checks for Esc twice and the shortcut open |
| 2 Windows automation foundation | Approved; Outlook spike and other items open |
| 3 Cloud AI foundation | In progress ([plan](docs/milestones/m3-plan.md) approved) |
| 4 to 9 | Not started |

## Read this first

- [Milestone 3 report](docs/milestones/m3-report.md): the Gemini connection, its test results and measurements, and what is still open.
- [Milestone 2 report](docs/milestones/m2-report.md): the automation engine, its reviews and test results, and what is still open.
- [Milestone 1 report](docs/milestones/m1-report.md): what was built, the test results and measurements, and what is still open.
- [Milestone 0 report](docs/milestones/m0-report.md): what was inspected, what was found, and the decisions that need the owner.
- [Product requirements](docs/product/requirements.md)
- [Architecture overview](docs/architecture/overview.md)
- [All documents](docs/README.md)

## Planned stack

Tauri 2, React and TypeScript for the windows; Rust for everything that touches the system: the agent, Windows UI Automation, speech, storage and credentials. Cloud models first (bring your own key), local and hybrid modes later. Details in [the architecture overview](docs/architecture/overview.md).
