# Milestone 3 report: AI providers

Date: 25 December 2026. **Approved by the owner on 25 December 2026 with Gemini only**, OpenAI to follow when there is a key, and with the open items in section 5. Built on branch `milestone-3` and merged into main on 25 December 2026. Scope from the [plan](m3-plan.md): EsyPilot can keep a key for an AI provider, choose a model, check that it works, talk to it and count what it uses. Nothing in EsyPilot acts on a model's words yet; that is Milestone 4.

**Gemini works. OpenAI is not built: it waits for the owner's key (D-040).** Anthropic has an adapter that was built first and has never spoken to the real service; it is not offered in the app. OpenRouter and Groq are on hold.

## 1. Exit criteria

| Criterion | Result |
|---|---|
| Each adapter passes its tests against recorded real replies | **Gemini: met.** OpenAI: open. Anthropic: open (samples from its documentation only, which do not count) |
| One live Test connection on the cheapest model with tools and one on the owner's choice | **Gemini: met.** The owner's own test on 3.8 Flash passed; 14 of 14 current models passed, Flash-Lite included. OpenAI, Anthropic: open |
| No leak, invented key | **Met.** Not found in the database, settings, logs, any file of the data folder, the browser profile or any message to the windows, also not as Base64 or URL-encoded. Searched in seven of the eight runs (one stopped early, section 2); each time 8 files in use could not be read |
| No leak, the owner's real key | **Open.** `esypilot --find-key` found nothing, but only in the private copy of the folders that the Claude app shows its programs. The owner must run it in their own PowerShell |
| Nothing is sent before a key is given and a button pressed | **Met.** 0 requests |
| Idle: no open connections | **Met** |
| Idle: CPU unchanged, at most 5 MB more private memory | **Met** (section 3) |
| Milestone 1 checks and the Milestone 2 suite as before | **Met**, with the known failure `apps_focus_window` (section 2) |

## 2. Tests

All on the final build, on mains power, 25 December 2026.

| Test | Runs | Result |
|---|---|---|
| Unit tests | 1 | 50 of 50 |
| Milestone 1 self-test | 7 | 16 of 16 each time, Esc twice included |
| Milestone 2 automation suite with real File Explorer and Excel | 1 | 71 passed, **1 failed** |
| Milestone 2 automation suite without them | 2 | 67 passed, **1 failed** each time |
| The provider screen in the real app, against a stand-in for Google (`provider-check.mjs`) | 8 | 68 of 68 in the last six; **1 and 5 failures** in the first two (below) |

- **`apps_focus_window` fails, as it did in the last six complete runs of Milestone 2.** Windows does not let a background program bring the first test window back to the front. It must be solved before Milestone 4 uses that tool.
- **The failures of `provider-check.mjs` were in the script.** It pressed Enter before EsyPilot had moved the keyboard focus, so the key reached nothing and no test started; EsyPilot's log confirms that. The script now waits for the focus, and five runs in a row then passed. It still fails if the focus never comes.
- One run of the *Milestone 2* build, made for comparison, failed `dodo_stays_drawn` once. No run of Milestone 3 did.
- `hook_order_check` and two `diag_` entries record something and have no pass or fail.

**What is real and what is not.** Real: the owner's test, the test of all 15 listed models, and 11 recorded replies from 3.8 Flash, which the unit tests replay. Simulated on this PC: overload, silence, dropped connections, redirects, running out of credit, a blocked account. Made from a recording: bad JSON and a cut stream.

## 3. Measurements

Milestone 2 (893a844, built in its own folder) and Milestone 3 in turn, six runs each. Each figure is the median of the six per-run medians, with their range. All of EsyPilot's processes are counted, WebView2 included. No key was saved in these runs.

| Phase | Build | CPU % of machine | Working set MB | Private MB |
|---|---|---|---|---|
| Idle, main window open | Milestone 2 | 0.24 (0.16 to 0.49) | 564 (557 to 572) | 259 (258 to 288) |
| | Milestone 3 | 0.40 (0.16 to 0.74) | 566 (564 to 574) | 261 (258 to 287) |
| Busy: cursor moving, Dodo listening | Milestone 2 | 3.26 (2.78 to 3.74) | 557 (553 to 578) | 256 (253 to 283) |
| | Milestone 3 | 3.24 (2.77 to 3.75) | 565 (562 to 583) | 257 (255 to 283) |
| Idle after busy | Milestone 2 | 0.33 (0.00 to 0.98) | 558 (556 to 584) | 258 (255 to 287) |
| | Milestone 3 | 0.08 (0.00 to 1.56) | 568 (564 to 595) | 260 (256 to 287) |
| Idle, main window closed | Milestone 2 | 0.00 (0.00 to 0.16) | 440 (434 to 468) | 183 (181 to 213) |
| | Milestone 3 | 0.00 (0.00 to 0.65) | 447 (446 to 476) | 182 (181 to 212) |

- **CPU:** no clear difference. Idle is a little higher in one phase and lower in another, inside the spread.
- **Private memory:** between 0.5 MB less and 1.8 MB more. One run in six of each build used about 28 MB more than its others; it is not new.
- **After Gemini has been used** (stand-in, eight runs): EsyPilot's own process grew by 0.6 to 1.1 MB. The stand-in uses plain http, so what an encrypted connection adds was not measured.
- **Program size:** 16.2 MB, from 12.8 MB.
- **Milestone 2 targets still hold:** UI Automation +0.6 MB; fixture snapshot 92, 96 and 94 ms (target 300); Explorer 82 ms (target 1 s); Excel 215 ms.
- **Gemini 3.8 Flash:** first words after 1.7 to 3.4 s, 7.6 s for a reasoning question. In a long conversation 70% of what was sent was reused at a lower price.

## 4. What was built

| Part | Where |
|---|---|
| Connection, time limits, errors, at most two retries | `src-tauri/src/gateway/http.rs`, `mod.rs` |
| Gemini and Anthropic adapters | `gateway/gemini.rs`, `gateway/anthropic.rs` |
| Keys in Windows Credential Manager | `gateway/keys.rs` |
| Connection test | `gateway/check.rs` |
| Recording, all-models test, search for the key | `gateway/record.rs` (`--record-provider`, `--check-models`, `--find-key`) |
| Saved provider and usage | `provider.rs`, database versions 3 and 4 |
| The AI provider card | `src/main/provider.tsx` |

## 5. Open

For the owner: run `--find-key` in their own PowerShell. The milestone was approved without a reported result, so this criterion stays open.

Later:
- OpenAI adapter (step 7), then Anthropic, OpenRouter and Groq if wanted (steps 8 and 9).
- `apps_focus_window`, before Milestone 4.
- Outlook spike (Milestone 2, step 10).
- Usage is EsyPilot's own count, not the bill. Replies that ended before Google counted them are listed, not estimated; a request under way when EsyPilot closes is not counted.
- Gemini 3.8 Flash doubles in price on 1 January 2027.
