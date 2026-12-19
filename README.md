# EsyPilot-Dodo

EsyPilot is a voice-first assistant for Windows that carries out desktop tasks you ask for, shows every step while it works, and asks before anything that cannot be undone. Dodo is its desktop companion: a small animated character that you talk to, and the face of the agent.

An EsyAI product. Separate from EsyType.

## Status

**Milestone 0 (discovery and architecture): awaiting the owner's approval.** There is no application code yet, by design. Nothing in this repository works as a product today.

| Milestone | State |
|---|---|
| 0 Discovery and architecture | Documents written, waiting for approval |
| 1 Desktop foundation | Not started |
| 2 to 9 | Not started |

## Read this first

- [Milestone 0 report](docs/milestones/m0-report.md): what was inspected, what was found, and the decisions that need the owner.
- [Product requirements](docs/product/requirements.md)
- [Architecture overview](docs/architecture/overview.md)
- [All documents](docs/README.md)

## Planned stack

Tauri 2, React and TypeScript for the windows; Rust for everything that touches the system: the agent, Windows UI Automation, speech, storage and credentials. Cloud models first (bring your own key), local and hybrid modes later. Details in [the architecture overview](docs/architecture/overview.md).
