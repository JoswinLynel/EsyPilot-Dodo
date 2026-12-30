# Risk register

Status: Milestone 0, 19 December 2026. Likelihood and impact: H, M, L. Reviewed at the end of every milestone.

| ID | Risk | L | I | Mitigation | When |
|---|---|---|---|---|---|
| R-01 | On hold with Outlook (D-064). New Outlook's web-based compose window does not expose recipients, body or Send reliably to UI Automation | M | H | Read-only spike in M2 before any Outlook code; fallback to Graph with sign-in for Microsoft accounts | M2 |
| R-02 | Closed: Gmail is connected directly (D-064). The owner's Outlook account is Gmail or IMAP, so Graph cannot help | M | M | Ask now (D-016); UI Automation path does not depend on Graph | M0 |
| R-03 | Prompt injection through emails, documents or pages leads to an unwanted action | M | H | Untrusted-content labelling, per-task tool scoping, approvals on read-back payloads, recipient highlighting, injection test cases | M4, M5 |
| R-04 | A generic tool performs a consequential action that the label classifier misses | M | H | Target-based risk rules, adapter overrides, sensitive-app defaults, approval, Esc twice, audit log | M2, M4 |
| R-05 | Speech recognition slower than the 0.5 to 2 s target on CPU-only laptops (Base 2.3 to 2.6 s here) | H | M | Shortened window with repetition guard; Tiny option; honest figures in setup | M4 |
| R-06 | Names misrecognised ("Cecilia") lead to wrong recipients | M | H | Prompt biasing with known names; disambiguation always shows full addresses; never guess | M4, M5 |
| R-07 | Dodo's rendered animation art cannot be produced to the quality of the references in time | H | M | Decide the art pipeline early (D-011); placeholder until then; reduced first customisation; packs keep art separate from code | Before M4 |
| R-08 | A green bird mascot reads as a copy of a well-known one | M | M | Original dodo silhouette; stone default body with sage accents (D-015) | Design |
| R-09 | WebView2 windows use more memory than an always-on companion should | M | M | Native cursor window; sized-to-content Dodo window; `main` freed on close; measured budgets in M1 | M1 |
| R-10 | Focus rules stop the agent bringing a target window forward | M | M | Act right after the person's shortcut press (focus is allowed then); UIA focus where possible; foreground checks and clear failure messages | M2 |
| R-11 | A hung application freezes automation | M | M | Dedicated UIA threads, connection and transaction timeouts, no root-element enumeration | M2 |
| R-12 | Duplicate email after a crash or retry | L | H | `attempting` record before consequential actions; never auto-retry; outcome-unknown state | M4 |
| R-13 | Provider tool-calling quality varies, especially on OpenAI-compatible endpoints | H | M | Capability probe; tool calling marked verified only after the probe; recommended models per provider | M3 |
| R-14 | Provider APIs change (versions, models, parameters) | M | M | Adapters isolated; version headers pinned; recorded fixtures; check docs at the start of M3 | M3 |
| R-15 | Shortcut collisions with EsyType or other assistants | M | L | Default avoids EsyType's keys; registration check in setup (D-013) | M1 |
| R-16 | Elevated, secure-desktop or inaccessible apps cannot be automated | H | L | Detect and explain; OCR or vision fallback only with permission | M2 |
| R-17 | Tests type into or close the owner's own windows | L | H | Tests drive only their own fixture windows, select by process, clean up only their own processes | All |
| R-18 | C: drive fills during builds or model downloads | M | M | Builds, caches and models on D:; check free space before large steps | All |
| R-19 | Scope: the brief describes far more than one release can hold | H | M | Milestone gates with owner approval; first release limited as in the requirements | All |
| R-20 | Laptop on battery throttles hard and timing tests fail or mislead | H | L | Measure and regress on mains power; record power state with every benchmark | All |
