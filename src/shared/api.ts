import { invoke } from "@tauri-apps/api/core";

export type Settings = { dodo: boolean; cursor: boolean; shortcut: string; tone: Tone; speak: boolean };
export type Tone = "mint" | "sky" | "peach" | "stone";
export type AppState = {
  settings: Settings;
  problem: { reset: string[]; kept: string | null };
  shortcut_ok: boolean;
  version: string;
  data_dir: string;
  /** Whether tasks can be sent, or what is missing in Settings: a key, or its test. */
  tasks: "ready" | "key" | "test";
  /** This PC can turn speech into text. */
  voice: boolean;
};
/** How Dodo looks (decision D-022). The Rust core sends the first five; the others follow the task (`faceOf`). */
export type Mood = "idle" | "listening" | "hearing" | "speaking" | "stopped" | "thinking" | "working" | "waiting" | "done" | "problem";
/** Speech that started nothing: why, and the words if there were any (src-tauri/src/speech/mod.rs, `tell`). */
export type Said = { text: string; problem: string };

/** Why talking to the provider failed (src-tauri/src/gateway/mod.rs, `Kind`). */
export type Problem = "key" | "account" | "no_credit" | "limit" | "busy" | "network" | "silent" | "model_unavailable" | "too_long" | "cut_short" | "declined" | "rejected" | "unexpected" | "stopped";
/** Gmail as the window may know it: that the codes and the sign-in are saved, never what they are. */
export type Gmail = {
  address: string | null;
  /** The name under each email. */
  name: string;
  contacts: boolean;
  /** Google no longer accepts the sign-in. */
  ended: boolean;
  signed: boolean;
  codes: boolean;
  busy: "browser" | "finish" | "leave" | null;
  /** src-tauri/src/gmail/mod.rs, `Problem`; `said` is its sentence. */
  problem: string | null;
  said: string | null;
  /** Disconnected here, but Google could not be told. */
  left: boolean;
};
/** The AI provider as the window may know it: that a key is saved, never the key. */
export type Provider = {
  saved: string | null;
  models: { id: string; name: string }[];
  model: string | null;
  recommended: string;
  ready: boolean;
  test: { at: string; key: boolean; answers: boolean; tool: boolean; problem: Problem | null } | null;
  busy: "check" | "test" | "remove" | "model" | null;
  refused: Problem | null;
  /** Tokens this month; `cached` is the part of `sent` that Google had kept and charges less for. */
  sent: number;
  received: number;
  cached: number;
  /** Requests missing from them: they ended before Google said how many tokens they used. */
  uncounted: number;
};

export const appState = () => invoke<AppState>("app_state");
export const saveSettings = (settings: Settings) => invoke<AppState>("save_settings", { settings });
export const cursorDemo = () => invoke<void>("cursor_demo");
export const dodoLayout = (width: number, height: number, panel: boolean, take: boolean) => invoke<void>("dodo_layout", { width, height, panel, take });

/** A question before a step, or a pause (src-tauri/src/agent/mod.rs, `Card`). Names and values come from the app's window. */
export type Card = { title: string; holds: [string, string][]; why: string; path: string; yes: string; no: string; kept: string; permission: boolean; needs_you: boolean; note: string; mail: Letter | null; picks: [string, string][] };
/** An email as it will go out. People as name and address, files as name and bytes. */
export type Letter = { from: string; to: [string, string][]; cc: [string, string][]; subject: string; text: string; files: [string, number][] };
export type Step = { what: string; state: "acting" | "done" | "failed" | "stopped" | "not started" | "not confirmed" | "said no" | "unknown"; failed: number };
export type Task = {
  state: "understanding" | "planning" | "question" | "acting" | "approval" | "checking" | "paused" | "done" | "failed" | "cancelled" | "interrupted";
  request: string;
  heard: boolean;
  note: string;
  /** What became of this task's emails, once it has ended. */
  told: string;
  /** What is still to do, as the model sees it. */
  plan: string[];
  /** What was really done. */
  steps: Step[];
  place: string;
  ask: Card | null;
  unsure: boolean;
  problem: Problem | null;
  /** Where the person has to go before this can work, or to see what happened. */
  help: "connect" | "sign_in" | "settings" | "gmail" | null;
  /** Google has the email, so it cannot be stopped any more. */
  sending: boolean;
  work_ms: number;
  here_ms: number;
  closed_ms: number | null;
  /** The number an answer must name. */
  card: number;
  stopping: boolean;
  pausing: boolean;
};
export const taskView = () => invoke<Task | null>("task_view");
export const taskStart = (request: string, heard: boolean) => invoke<void>("task_start", { request, heard });
export const taskAnswer = (card: number, said: "yes" | "always" | "no" | "words" | "pick", words = "") => invoke<boolean>("task_answer", { card, said, words });
export const taskPause = () => invoke<void>("task_pause");
export const taskStop = () => invoke<boolean>("task_stop");
export const taskDismiss = () => invoke<void>("task_dismiss");
export const panelOpen = (page: "settings" | "key" | "credits" | "email" | "gmail") => invoke<void>("panel_open", { page });

export type Grant = { kind: "app" | "folder"; id: string; name: string; since_ms: number };
export const permitsList = () => invoke<Grant[]>("permits_list");
export const permitsRemove = (g: Grant) => invoke<Grant[]>("permits_remove", { kind: g.kind, id: g.id });

/** EsyPilot's keyboard watch does not see Esc while one of its own windows is in front (D-027), so each window looks
    itself. `once` runs if no second Esc comes. The time is the one in src-tauri/src/keyhook.rs. */
export function onEsc(twice: () => void, once?: () => void) {
  let timer = 0;
  const down = (e: KeyboardEvent) => {
    if (e.repeat || e.defaultPrevented) return;
    const waiting = timer !== 0;
    clearTimeout(timer);
    timer = 0;
    if (e.key !== "Escape") return;
    if (waiting) twice();
    else timer = window.setTimeout(() => { timer = 0; once?.(); }, 500);
  };
  window.addEventListener("keydown", down);
  return () => { clearTimeout(timer); window.removeEventListener("keydown", down); };
}

export const providerState = () => invoke<Provider>("provider_state");
export const providerSaveKey = (key: string) => invoke<Provider>("provider_save_key", { key });
export const providerRemoveKey = () => invoke<Provider>("provider_remove_key");
export const providerSetModel = (model: string) => invoke<Provider>("provider_set_model", { model });
export const providerTest = () => invoke<Provider>("provider_test");
export const providerStop = () => invoke<void>("provider_stop");
export const providerPage = (page: "keys" | "billing") => invoke<void>("provider_page", { page });
export const gmailState = () => invoke<Gmail>("gmail_state");
export const gmailCheck = () => invoke<Gmail>("gmail_check");
/** Without codes, the saved ones are used. */
export const gmailConnect = (id?: string, secret?: string) => invoke<Gmail>("gmail_connect", { id, secret });
export const gmailStop = () => invoke<void>("gmail_stop");
export const gmailName = (name: string) => invoke<Gmail>("gmail_name", { name });
export const gmailDisconnect = () => invoke<Gmail>("gmail_disconnect");
export const gmailPage = (page: "setup" | "clients" | "connections" | "signin") => invoke<void>("gmail_page", { page });

/** Names people see for settings keys. */
export const settingNames: Record<string, string> = { dodo: "Show Dodo", cursor: "Agent cursor", shortcut: "Shortcut", tone: "Dodo's colour", speak: "Spoken replies" };
