# Milestone 3 plan: cloud AI foundation

Status: **approved by the owner on 25 December 2026**, with decisions D-036 to D-041. The milestone itself was approved the same day with Gemini only. The work was done on the `milestone-3` branch and merged into main on 25 December 2026; steps 1 to 6, 10 and 11 are done ([report](m3-report.md)); step 7 waits for an OpenAI key; one check of step 6, the search for the real key in the owner's own files, is still to be run. The Gemini adapter passed its live Test connection with the owner's own key on 25 December 2026 (Gemini 3.8 Flash: key accepted, model answers, uses a tool; 272 tokens sent, 95 received). Recorded replies, cache reads and measured pauses followed the same day (section 7). The owner has a Gemini key with prepaid credits and will get an OpenAI key later, so Gemini comes first and OpenAI second; Anthropic, OpenRouter and Groq wait until the owner has keys for them (D-040). The owner approved step 5's design on 25 December 2026.

Scope from the [roadmap](roadmap.md#milestone-3-cloud-ai-foundation). Design from the [model gateway](../architecture/model-gateway.md), the [security model](../architecture/security-model.md) and the [testing strategy](../testing/strategy.md). The providers' documentation was read again on 25 December 2026 (risk R-14), and four points in the approved gateway design no longer hold. Section 4 lists them.

## 1. What Milestone 3 delivers, and what it does not

**Delivers:** EsyPilot can talk to a cloud AI model with the person's own key, safely:
- choose a provider, paste a key once, choose a model, test the connection;
- the key kept only in Windows Credential Manager;
- replies that stream in, and tool requests that arrive complete and checked;
- one set of plain error messages for every provider, with careful retries;
- a count of tokens used, per provider, model and day.

**Does not deliver:**
- **No tasks yet.** The model is not connected to the automation engine: the only tool it is offered is a harmless one that proves tool calling works. "Open Excel" by voice is Milestone 4.
- No chat page, voice, panel or approvals (Milestone 4). No full setup wizard (FR-25): only the provider and key part, in Settings.
- No local models (Milestone 7) and no automatic change of provider, ever.
- No prices or cost estimates: they change too often to build in.
- No work on Dodo. The focus stays on the assistant with its own pointer.

## 2. What the owner needs to give

| # | What | Needed for | Blocks |
|---|---|---|---|
| 1 | Which providers you have, or will get, an API key for: Anthropic, OpenAI, Google Gemini, OpenRouter or Groq. A ChatGPT or Claude app subscription is not by itself an API key | Live checks | Each provider's own live check |
| 2 | You paste each key into EsyPilot yourself. Never into this chat, a file or a terminal | Steps 5 to 9 | The same |
| 3 | A yes to a few small paid requests on your keys. Expected: a few cents per provider for the whole milestone, on the cheapest models. A low spending limit in the provider's own console is a good extra | Steps 6 to 9 | The same |
| 4 | A yes to 11 more code libraries for secure connections. All are already on this PC, so nothing is downloaded | Step 1 | Everything |
| 5 | A look at the design of the provider screen before it is built | Step 5 | The screen, so also the live checks |

Steps 1 to 4 need only item 4.

## 3. Structure

New code in `src-tauri/src/gateway/`. It knows nothing about `automation/`; the agent loop joins them in Milestone 4.

| Module | Does |
|---|---|
| `gateway/mod.rs` | The internal request, reply and error types; retries; choosing the adapter |
| `gateway/http.rs` | One HTTPS client, the server-sent events reader, time limits, cancelling |
| `gateway/anthropic.rs` | Messages API |
| `gateway/openai.rs` | Responses API, for OpenAI itself |
| `gateway/openai_compat.rs` | Chat Completions, for OpenRouter, Groq and other compatible services; later llama.cpp |
| `gateway/gemini.rs` | Interactions API |
| `gateway/keys.rs` | Credential Manager, and a `Secret` type that cannot be printed, logged or sent to a window |
| `gateway/check.rs` | "Test connection": the capability probe |

The four adapters are a plain Rust `enum`, not a plug-in system: there are four, all known.

**Storage.** Two migrations, the third with two tables and the fourth with one column more (`uncounted`, step 10): `provider` (which service, since when a key is saved, its models, the chosen one, the last test) and `usage` (day, provider, model, requests, tokens in, out, read from cache). No key or part of a key. The address is kept with the key in Credential Manager, not here.

**Dependencies.** `reqwest` 0.13.5 with `rustls` and `ring`. A scratch project compiled and created a client with them offline on this PC in 42 seconds; no real secure connection has been made yet. They add 11 libraries to the lockfile: getrandom 0.2.17, hyper-rustls, ring, rustls, rustls-pki-types, rustls-platform-verifier, rustls-webpki, subtle, tokio-rustls, untrusted and zeroize. Certificates are checked against Windows' own store, with none pinned (Anthropic is changing its certificates and asks clients not to pin). Credential Manager needs one more feature of the `windows` library already used.

Considered and not chosen: Windows' built-in WinHTTP (no new libraries, but much more unsafe code around the most sensitive data), and Anthropic's official Rust SDK (beta, a download, and one provider only).

## 4. What changed since the gateway was designed

| Approved design | What the documentation says now | Proposal |
|---|---|---|
| OpenAI through Chat Completions (D-006) | From GPT-5.4, Chat Completions does not support tool calling unless reasoning is off, and the current GPT-6.3 Astra and GPT-6.2 Sol cannot turn it off ([migration guide](https://developers.openai.com/api/docs/guides/migrate-to-responses), [models](https://developers.openai.com/api/docs/models)) | OpenAI gets its own adapter on the Responses API (D-036) |
| Gemini through `generateContent` | Still supported but "legacy"; the Interactions API is recommended for new projects and also streams tool arguments ([overview](https://ai.google.dev/gemini-api/docs/interactions)) | Use the Interactions API (D-036) |
| Messages hold text, images, tool calls and results | All three makers return sealed reasoning data that must go back **unchanged** on the next turn. Newer Claude models reject a conversation whose earlier turns were edited ([errors](https://platform.claude.com/docs/en/api/errors)) | A sealed `Provider` part, and a history that can only be added to |
| A tool starts as soon as its arguments are complete, while the model may still be writing (gateway §7) | Anthropic: run tools only when the reply ends with the stop reason `tool_use`; a refusal or a length limit can cut a call short ([streaming](https://platform.claude.com/docs/en/build-with-claude/streaming)) | Tools are handed over only when the whole reply has ended properly (D-038) |

Smaller changes:
- OpenAI and Gemini **store conversations by default** (Gemini for 55 days on the paid tier). EsyPilot always sends `store: false` (D-037).
- Newer Claude models refuse a forced tool call, so the probe asks for the tool in words.
- Recommended models, as a starting suggestion until Milestone 4 measures real tasks: Claude Sonnet 5.6, GPT-6.2 Sol, Gemini 3.8 Flash. The person's choice always wins. Gemini 3.8 Flash is the owner's choice (25 December 2026), to keep costs low, although Google lists it as the previous generation. Its price ($0.75 in, $3.75 out per million tokens) doubles on 1 January 2027 to Helium's $1.50 and $7.50; Gemini 3.5 Flash-Lite costs $0.30 and $2.50. Every model EsyPilot lists must work with it: `esypilot --check-models gemini` runs the connection test on each, two short requests per model.

After approval, step 1 corrects the gateway document.

## 5. Key designs

### The key

1. The key is pasted into a password field in the main window and goes to Rust once, in one command. The field is cleared at once.
2. Rust checks it with the provider's model list, which uses no tokens, then saves it in Credential Manager under `EsyPilot/<provider>/<id>`, for this Windows user on this PC.
3. The window gets back that a key is saved and since when, never the key or any part of it. There is no command that returns it.
4. **A key belongs to one address.** Changing the address of a compatible service asks for the key again. Only `https` is allowed, except to this PC itself. Redirects are not followed, so a key cannot be led elsewhere.
5. "Remove key" deletes it from Credential Manager after asking.

The roadmap says no key may appear in "any webview message". Pasting it into the window is one such message, on the way in. This plan reads the rule as: **once in, never out**, and the test checks every message from Rust to the windows. The stricter alternative is Windows' own credential dialog, so that the key never touches our window; it looks dated and cannot explain the steps. This is the owner's call (D-041).

**Tests never touch the owner's keys.** The data folder rule does not cover Credential Manager, which is shared by the whole Windows user. So test modes use another name, `EsyPilot-Test/<run>/`, with invented keys, and delete only what they made.

### A reply

- The adapter turns the provider's stream into the same few events: text, tool call, usage, end. Unknown events are ignored, as the providers ask.
- Tool arguments arrive in pieces, are joined, and must parse as strict JSON. Bad JSON goes back to the model as an error; it is never repaired or run.
- A stream that stops without its proper ending is an error, never a short answer.
- Limits: 10 s to connect, 180 s of complete silence. It was 90 s until step 6 measured real pauses: Gemini sends nothing until it has finished reasoning, 7.6 s for 960 tokens on 3.8 Flash. The longest reasoning the connection test allows would take over a minute at that speed, and longer on slower models; a limit that is too short pays for the same reasoning again.
- **Stopping:** one cancel signal closes the connection at once, and nothing that arrives later is used. Milestone 4 connects Esc twice to it.

### Errors and retries

| What the person sees | Cause | Retried |
|---|---|---|
| The key was not accepted | Wrong, revoked or expired | No |
| The account has no credit, or has reached its limit | Billing, spending cap | No |
| Busy, trying again | Rate limit, overload, server fault | At most twice, waiting as long as the provider asks |
| No connection, or the provider stopped answering | Network, timeout | At most twice |
| This model is not available to your account | Wrong or retired model | No |
| The conversation is too long for this model | Context limit | No |
| The model declined this request | Refusal | No, and no other model is tried |
| The provider did not accept the request | Our mistake, with the request number for the log | No |

A retry throws away the unfinished reply. Tool calls are only handed over at the end, so a retry can never run a tool twice. Logs hold the provider, model, status, request number, timings and token counts; never the key, the request or the reply.

### Test connection

Two short requests: the model is asked to call one harmless tool with a code word, gets the result, and must use it in its answer. This proves streaming, tool calling and the return of sealed reasoning data. Only then is tool calling marked **checked**. A model that fails can be kept, but EsyPilot says it cannot do tasks. The same check runs again when the model or key changes.

### Caching and privacy

- The instructions and the tool list stay in a fixed order, so providers can reuse them; Anthropic also gets its cache marker. Step 6 onwards proves this from the providers' own cache counts.
- The screen says, before a key is saved, what will go to the provider once tasks exist. For Gemini it adds that Google uses free-tier content to improve its products, and paid-tier content not. For Claude Opus 5.6 and Fable 5.2 it adds that Anthropic requires 30 days of retention. `store: false` turns off stored conversations; it does not replace a provider's own terms.

## 6. The screen

Settings gets an "AI provider" section: provider, key, model, Test connection, and tokens used. The sidebar shows its state in place of "No AI provider yet" and opens the section; Home says what to do first, and still says that tasks come later. EsyPilot's own white and moss-green design applies (D-026). The unslop audit and the design are shown to the owner first (item 5). States to draw: none, checking, ready, key refused, no credit, offline, model cannot do tasks.

The design is on the canvas "EsyPilot redesign", page "AI provider keys": eleven drawings, one per state. **Approved by the owner and built on 25 December 2026.** Different from the drawings: OpenAI is listed as "Not available in EsyPilot yet", without buttons, until its adapter exists (D-040); a check or test can be stopped; refusals the drawings did not cover have their own sentences; Edge's eye button, which would show the pasted key, is turned off.

Facts it rests on, from Google's documentation (25 December 2026):
- Prepaid credits at zero stop every key of that billing account, with status 402. New credits can take a while to count; Google gives no time.
- A new key can be refused for about a minute. Older keys without a restriction to the Gemini API are rejected.
- Seen from the real service, with an invented key: a wrong key gives status 400 with the reason `API_KEY_INVALID`, not 401, and streamed requests wrap the error in a list. The adapter knows both.

**Checked** with `node scripts/provider-check.mjs <EsyPilot.exe> <empty folder>`: it drives the real app by keyboard through every state against a stand-in for Google on this PC, takes a picture of each, and does the no-leak search of section 8 with invented keys. It proves EsyPilot's side only. The stand-in is accepted only from a run with its own data folder, and only on this PC. Result on the release build, 25 December 2026: 53 of 53 with 47 unit tests passing; with the recording command and the check of every model added, 65 of 65 and 50. The Milestone 1 self-test, three runs: everything passes except "Esc twice", skipped each time because another window came forward during its 960 ms pause (known, see the Milestone 2 report; its quick half worked).

## 7. Order of work

Each step ends with its tests passing before the next starts.

| Step | Work | Proven by |
|---|---|---|
| 1 | Libraries, internal types, add-only history, corrected gateway document | Offline release build; all Milestone 1 and 2 unit tests still pass; sealed parts come back byte for byte |
| 2 | Keys in Credential Manager, the `Secret` type | Save, read, replace and remove with invented keys under the test name; the owner's entries listed before and after are the same |
| 3 | HTTPS, event reader, limits, cancelling, retries | A small test server on this PC: pieces cut at every byte, silence, a dropped connection, redirects refused, each error in section 5, never more than two retries, cancelled within 100 ms |
| 4 | `anthropic` adapter | Samples from the documentation. These only guide the work and do **not** count as evidence |
| 5 | Provider table, the screen for Gemini and OpenAI (after the owner's OK) | Every state on screen; unslop check; keyboard only; the no-leak test (section 8) |
| 6 | `gemini` adapter, live, first recordings | The owner saves the key and presses Test connection. Recordings replay in the unit tests; cache reads seen; pauses measured |
| 7 | `openai` adapter, live, recordings, once the owner has a key | The same |
| 8 | Anthropic live, recordings | On hold until the owner has a key |
| 9 | `openai_compat` adapter, live, recordings | On hold until the owner has a key for OpenRouter or Groq |
| 10 | Usage table and its display | Totals equal the sums in the recordings |
| 11 | Milestone 1 self-test and Milestone 2 automation suite again, measurements, report | Numbers in the report, failures included |

**Recording.** A command, `esypilot --record-provider gemini <model> <empty folder>`, started by the owner in their own terminal, makes at most 12 requests with invented content and at most 1,000 output tokens each. It is the one developer mode that reads a real key; it reads only that provider's, writes only to the folder it is given and never writes to Credential Manager. It asks for the free model list, then makes 11 requests and never tries one again: text, one tool call and its answer, two tool calls and their answer, a reply cut short by its limit, a refused (invented) key, a reasoning question, and one long conversation of three turns for the cache. It notes the wait for the first piece and the longest pause after it. Because replies are limited to 1,000 tokens, those pauses are a lower bound for long reasoning. At the end it does section 8's search for the real key in EsyPilot's own files and prints only whether it was found. Bad JSON and a cut stream cannot be asked for; the tests make them from a recording and say so. It saves reply bodies only, never headers or our request headers, and refuses to save if the key appears anywhere. Each file is read through before it goes into the repository, because the repository is public.

**Result, 25 December 2026, with the owner's key.** Claude ran these at the owner's request.
- *Every model:* 14 of the 15 listed models passed the connection test: 3 Flash Preview, 3.1 Pro Preview, 3.1 Flash-Lite and its preview, 3.5 Flash, 3.5 Flash-Lite, 3.6, 3.7 and 3.8 Flash, 4 Carbon, 4 Helium, 4 Hydrogen, 4 Neon and Helium. `gemini-4-argon` answered 404: Google shut it down on 15 December 2026 and still lists it, so EsyPilot now leaves it out.
- *Recordings:* 11 real replies from 3.8 Flash replay in the unit tests, with Google's sealed reasoning replaced by invented data because it cannot be read before it is made public.
- *Cache:* 4,989 to 5,085 of about 7,100 tokens (70%) came from the cache in one long conversation. A first run with three separate questions got none; Google's documentation promises that only for Gemini 4.
- *Pauses:* first piece after 1.7 to 3.4 s, 7.6 s for the reasoning question; never more than 0.2 s afterwards.
- *Key search:* `esypilot --find-key` found nothing, but only in the private copy of the folders that Windows gives programs started by the Claude app. The owner must run it in their own PowerShell.

**Step 10, usage, 25 December 2026.** Every request is counted in one place when it ends, however it ends.
- *Counted with its tokens:* every reply Google finished, also one cut short by its limit. The month's total equals the sum of the ten charged recordings: 22,313 sent, 15,066 of them from the cache, 1,591 received.
- *Counted without tokens:* a reply that had begun and was stopped or lost. Google says it "may be billed" but not how much, so the card says how many there were and does not guess.
- *Not counted:* errors, and requests stopped before the first piece of a reply. Google does not charge for them (aistudio.google.com/docs/billing, read 25 December 2026).
- *Limits:* this is EsyPilot's own count, not the bill. A request under way when EsyPilot itself is closed is not counted, nor are `--record-provider` and `--check-models`. The card shows one total for all models; the database keeps it per day and model, for the Insights page.

## 8. Exit criteria

From the roadmap, with numbers:
- Each adapter passes its tests against **recorded real replies**: text, one tool call, two tool calls in one reply, bad JSON, a refused key, a cut stream. Replies that cannot be produced on purpose, such as overload, come from the test server and are labelled so.
- Each adapter passes one live Test connection with the owner's key, on the provider's cheapest model that supports tools, and one on the model the owner chooses.
- **No leak:** a unique invented key goes through the real screen and real code. A search of the database, settings, logs, every file in the data folder and every message from Rust to the windows finds none of it, nor its Base64 or URL-encoded form. After the live checks EsyPilot runs the same search for the real key itself and prints only "found" or "not found".
- Nothing is sent to any provider before the person has saved a key and pressed a button.
- With EsyPilot idle: no open connections, idle CPU unchanged, and no more than 5 MB extra private memory. Program size is reported.
- All Milestone 1 checks and the Milestone 2 suite give the same results as before. `apps_focus_window` fails today and is reported as failing, not hidden.

## 9. Risks

| Risk | Effect | Plan |
|---|---|---|
| Providers change again (R-14) | An adapter stops working | One file each; the Claude API version is fixed at `2026-10-21`; recordings show what changed |
| Weak tool calling on compatible services (R-13) | Tasks fail later | Nothing is trusted until Test connection passes on that model |
| The no-leak test misses a path | A key exposed | `Secret` cannot be printed or serialised by accident, only one function can read it, and the test searches everywhere else |
| Pages, emails or replies that carry instructions (R-03) | Unwanted actions | Nothing can act in this milestone; approvals come first in Milestone 4 |
| Test server and recordings hide real behaviour | False confidence | Live check per adapter; the report keeps recorded, simulated and live results apart |
| Sealed reasoning data cannot move between models | Changing model in mid-task fails | A conversation keeps one provider and model; changing starts a new one |

Not part of this milestone but needed before the next: a reliable, permitted way to bring a window forward (`apps_focus_window`), and the Outlook spike (Milestone 2, step 10).

## 10. Decisions, accepted with the plan

- **D-036:** four adapters instead of three. OpenAI uses its Responses API, Gemini its Interactions API, and `openai_compat` stays for the other services. Replaces D-006.
- **D-037:** EsyPilot keeps the conversation itself and always asks providers not to store it.
- **D-038:** tools are handed over only after the whole reply has ended properly.
- **D-039:** `reqwest` with `rustls` and `ring`, the 11 libraries in section 3, all already on this PC.
- **D-040:** an adapter without a key to test it is not built, is not offered in the app, and is listed as **open** in the report, not as passed. Gemini comes first, then OpenAI, in the order of section 7.
- **D-041:** "no key in any webview message" means once in, never out. Recommended over the Windows dialog because the screen can explain each step.
- **Owner's answers to section 2**, above all which providers there will be keys for.
