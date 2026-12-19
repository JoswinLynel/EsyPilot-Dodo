# Model gateway and provider interface

Status: proposed in Milestone 0. Provider facts are checked against each provider's documentation in Milestone 3 before code depends on them.

## 1. Purpose

The orchestrator speaks one internal format. Adapters translate it to each provider. Swapping the provider or model changes nothing in the agent, the tools or Windows automation. Local mode later is "another provider at localhost" plus model management.

All provider HTTP calls are made from Rust (`reqwest` with streaming). Keys are read from Windows Credential Manager inside Rust and never reach a webview.

## 2. Three adapters cover the brief

| Adapter | Protocol | Covers |
|---|---|---|
| `anthropic` | Messages API, `tool_use` and `tool_result` blocks, server-sent events | Anthropic |
| `openai_compat` | Chat Completions with `tools`, server-sent events, configurable base URL | OpenAI, OpenRouter, Groq and other compatible endpoints; later also local `llama-server` (llama.cpp), which serves the same protocol |
| `gemini` | `generateContent` / `streamGenerateContent` with function declarations | Google Gemini |

Why not one adapter per brand: OpenRouter, Groq and similar services speak the OpenAI-compatible protocol; separate adapters would duplicate code with no gain. Why not only the OpenAI-compatible protocol for everyone: Anthropic and Gemini have compatibility layers, but tool streaming, prompt caching and error details are best through their own APIs. OpenAI's newer Responses API is left out of the first release unless Milestone 3 finds a feature the agent needs that Chat Completions lacks.

## 3. Internal types

```rust
pub struct ChatRequest {
    pub model: String,
    pub system: String,          // stable, cacheable
    pub tools: Vec<ToolSpec>,    // fixed order, cacheable
    pub messages: Vec<Message>,
    pub max_output_tokens: u32,
}

pub enum Part {
    Text(String),
    Image { mime: String, data: Bytes },
    Document { mime: String, data: Bytes },      // PDF where the model accepts it
    ToolCall { id: String, name: String, args: serde_json::Value },
    ToolResult { id: String, content: String, is_error: bool },
}

pub enum StreamEvent {
    TextDelta(String),
    ToolCallStarted { id: String, name: String },
    ToolCallDelta { id: String, json_fragment: String },
    ToolCallFinished { id: String, args: serde_json::Value },
    Usage { input: u32, output: u32, cached_input: u32 },
    Stopped(StopReason),          // EndTurn | ToolUse | MaxTokens | Refusal | Other
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;
    async fn list_models(&self) -> Result<Vec<ModelInfo>, GatewayError>;
    async fn probe(&self, model: &str) -> Result<Capabilities, GatewayError>;
    fn stream(&self, req: ChatRequest) -> BoxStream<'static, Result<StreamEvent, GatewayError>>;
}
```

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
4. The webview gets back only "key saved" and the last four characters, for recognition.
5. Models are listed; the person picks one; Rust probes it; capabilities are shown.

Keys are never written to SQLite, settings files, logs or local storage, and request logging redacts authorization headers.

## 6. Errors and retries

Normalised errors: `Auth`, `RateLimited { retry_after }`, `Overloaded`, `ContextTooLong`, `InvalidRequest`, `Network`, `Timeout`, `ProviderError`. Model calls have no side effects, so they are retried (at most twice, with backoff, honouring `retry_after`). Tool executions are never retried by the gateway; the orchestrator decides, and consequential actions are never retried automatically.

## 7. Speed and cost

- **Prompt caching.** The system prompt and tool list are identical on every turn of the agent loop. Anthropic caching is turned on with cache markers on that prefix; OpenAI and Gemini cache long identical prefixes implicitly, so the order is kept fixed. This cuts both latency and cost on every turn after the first.
- **Streaming.** Text streams to the panel; the first tool call starts executing as soon as its arguments are complete, while the model may still be writing.
- **Small context.** Pruned snapshots, results trimmed to what the next step needs.
- **Usage.** Token counts from each response are stored per provider, model and day. Costs are shown only as estimates and only where a price table is maintained; prices change, so they are not hard-coded in the first release.

## 8. Defaults and recommendations

The model list comes from the provider. EsyPilot marks a recommended model per provider for speed with reliable tool calling; for Anthropic that is the current Haiku or Sonnet generation (Haiku 5.5 or Sonnet 5.5 at the time of writing). The person's choice always wins.

## 9. Privacy

The setup screen and the panel state that the request, conversation and the pruned on-screen information of the apps being automated go to the chosen provider. Audio stays on the PC. Screenshots are sent only in the vision fallback, with permission per task. A task never switches provider on its own.
