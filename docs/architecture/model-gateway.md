# Model gateway and provider interface

Status: proposed in Milestone 0, corrected on 25 December 2026 against the providers' current documentation (D-036 to D-041).

## 1. Purpose

The orchestrator speaks one internal format. Adapters translate it to each provider. Swapping the provider or model changes nothing in the agent, the tools or Windows automation. Local mode later is "another provider at localhost" plus model management.

All provider HTTP calls are made from Rust (`reqwest` with streaming). Keys are read from Windows Credential Manager inside Rust and never reach a webview.

## 2. Four adapters cover the brief

| Adapter | Protocol | Covers |
|---|---|---|
| `anthropic` | Messages API, `tool_use` and `tool_result` blocks, server-sent events | Anthropic |
| `openai_compat` | Chat Completions with `tools`, server-sent events, configurable base URL | OpenRouter, Groq and other compatible endpoints; later also local `llama-server` (llama.cpp), which serves the same protocol |
| `openai` | Responses API, `store: false`, reasoning items sent back | OpenAI |
| `gemini` | Interactions API, `store: false`, thought steps sent back | Google Gemini |

Why not one adapter per brand: OpenRouter, Groq and similar services speak the OpenAI-compatible protocol; separate adapters would duplicate code with no gain. Why not only the OpenAI-compatible protocol for everyone: Anthropic and Gemini have compatibility layers, but tool streaming, prompt caching and error details are best through their own APIs. OpenAI has its own adapter because its newest models offer tool calling only through the Responses API (D-036).

## 3. Internal types

The types are in `src-tauri/src/gateway/mod.rs`; this is what they promise.

- **`Conversation`** belongs to one provider and one model, and can only be added to: something the person said, a model reply, tool results. Newer models reject a conversation whose earlier part changed. Another model means a new conversation.
- **`Reply`** exists only when the provider said the reply was complete (D-038). It holds the text, the tool calls, the token counts, and a sealed part: the provider's own blocks, hidden reasoning included, which go back exactly as they came, their fields in the same order. Nothing outside the gateway can read or change it.
- **`Event`** is what may be shown while a reply arrives: text, and "started again" after a retry. Tool calls are never in it.
- **`Error`** has a kind with a sentence for the person, and a detail for the log: status, the provider's error type and its request number. The provider's own message is left out, because it can quote the key or the conversation.
- **Adapters** are one `enum`, not plug-ins: there are four at most, and all are in this repository.
- **Stopping** is one signal. It closes the connection at once, and no event follows it.

Tool-call arguments arrive in fragments; the adapter assembles them and parses only when the call is finished, with a guarded parse. Invalid JSON is returned to the model as an error result instead of crashing the task (Anthropic documents this case for its fine-grained tool streaming; the same rule applies to every adapter).

## 4. Capabilities are detected, not assumed

```rust
pub struct Capabilities {
    pub streaming: Support,
    pub tool_calling: Support,     // Verified | Claimed | No
    pub parallel_tool_calls: Support,
    pub image_input: Support,
    pub pdf_input: Support,
    pub audio_input: Support,
    pub context_window: Option<u32>,
    pub max_output: Option<u32>,
    pub source: CapabilitySource,  // Probed | ListedByProvider | Default
    pub checked_at: DateTime,
}
```

- **Listed:** what the provider's model list says (Anthropic, OpenAI and Gemini have model list endpoints; OpenRouter's list includes supported parameters).
- **Probed:** "Test connection" sends a tiny request with one harmless tool and checks that a well-formed tool call streams back. Tool calling is marked Verified only after this probe passes.
- The agent needs streaming and verified tool calling. A model without them can be used for chat but not for tasks, and the interface says so.
- Results are cached per provider and model, and re-probed when the model or key changes.

Realtime audio is listed in the brief; it is not used in the first release, because speech is local.

## 5. Keys and setup flow

1. The person picks a provider (and a base URL for OpenAI-compatible endpoints).
2. They paste a key into a field in the `main` window. It goes to Rust once, through one command.
3. Rust validates it with the model list call, then stores it with `CredWriteW` under `EsyPilot/<provider>/<id>` in Windows Credential Manager.
4. The webview gets back only that a key is saved, and since when. No part of the key is shown (owner, 25 December 2026).
5. Models are listed; the person picks one; Rust probes it; capabilities are shown.

Keys are never written to SQLite, settings files, logs or local storage, and request logging redacts authorization headers.

## 6. Errors and retries

| Kind | When | Tried again |
|---|---|---|
| Key | The key was not accepted | No |
| Account | The key is right, but the provider refuses its account or project | No |
| No credit | No credit left, or the account's own spending limit reached | No |
| Limit | A usage quota is used up, which a short wait does not lift | No |
| Busy | Too many requests, or the provider is overloaded | At most twice |
| Network, Silent | No connection, a dropped one, or nothing received for 180 seconds | At most twice |
| Model unavailable, Too long, Cut short | The model is not offered to this account; the conversation or the reply does not fit | No |
| Declined | The model refused. No other model is tried on its own | No |
| Rejected, Unexpected | The provider did not accept the request, or answered in a way the adapter does not know | No |
| Stopped | The person stopped it | No |

A wait the provider names is kept, up to 30 seconds; for a longer one the person is told it is busy. Model calls have no side effects, so repeating one is safe. The gateway never runs tools; the orchestrator does, and consequential actions are never repeated automatically.

## 7. Speed and cost

- **Prompt caching.** The system prompt and tool list are identical on every turn of the agent loop. Anthropic caching is turned on with cache markers on that prefix; OpenAI and Gemini cache long identical prefixes implicitly, so the order is kept fixed. This cuts both latency and cost on every turn after the first.
- **Streaming.** Text streams to the panel; tool calls are handed over only when the whole reply has ended properly (D-038).
- **Small context.** Pruned snapshots, results trimmed to what the next step needs.
- **Usage.** Token counts are stored per provider, model and day. `Provider` reports each request when it ends, so no caller can forget one; a reply that began but ended before the provider counted it is stored as uncounted, not estimated. Costs are shown only as estimates and only where a price table is maintained; prices change, so they are not hard-coded in the first release.

## 8. Defaults and recommendations

The model list comes from the provider. EsyPilot marks a recommended model per provider for speed with reliable tool calling; for Anthropic that is Claude Sonnet 5.6 at the time of writing, for OpenAI GPT-6.2 Sol, for Gemini 3.8 Flash (the owner's choice, for its cost). The person's choice always wins.

## 9. Privacy

The setup screen and the panel state that the request, conversation and the pruned on-screen information of the apps being automated go to the chosen provider. Audio stays on the PC. Screenshots are sent only in the vision fallback, with permission per task. A task never switches provider on its own.
