# Changelog

## Unreleased

### Milestone 2: Windows automation foundation (in progress)

- Plan approved with D-030 to D-032 ([m2-plan.md](docs/milestones/m2-plan.md)).
- Step 1: the Windows features for UI Automation, Shell and OCR; the fixture window the automation tests drive (`scripts/fixture/fixture.ps1`); `esypilot.exe --automation-test <out.json>`, also run by `scripts/measure.ps1 -Mode automation-test`.

### Milestone 1: desktop foundation (20 December 2026)

- The Tauri app with three windows: `main` (Home, Tasks, Insights, Dodo, Settings, Help), `dodo` (Dodo, the capsule and the panel) and the native `cursor` window for the agent cursor. Tray, single instance, start minimised.
- EsyPilot's own look (D-026): white and moss green, a morning field with Dodo, iOS-style glass only on what floats. Dodo's colour is a setting (mint, sky, peach, stone).
- Dodo as a replaceable character pack with an animator that draws only when something moves (D-021); the Rust core sends only the assistant state (D-022).
- SQLite settings with per-key recovery (D-024), daily logs kept 7 days (D-023), the global shortcut with hold to talk and tap to type, Esc twice through a keyboard hook, power-throttling opt-out, capabilities per window.
- The shortcut is Win+Alt+Space by default and can be changed in Settings; a shortcut another app owns is refused, and one that stops working is shown on every page and in the tray (D-028).
- Fixed: Dodo disappeared from the desktop after its panel was closed.
- Memory baseline recorded per process; GPU-off rendering measured and deferred (D-029).
- A self-test (`esypilot --self-test <file>`) with 16 checks and a resource sampler (`scripts/measure.ps1`); report in `docs/milestones/m1-report.md`.

### Milestone 0: discovery and architecture (19 December 2026)

- Requirements, architecture, decisions, roadmap, risk register, testing strategy and design direction in `docs/`.
- No application code yet; waiting for the owner's approval before Milestone 1.
