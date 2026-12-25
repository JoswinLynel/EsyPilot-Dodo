import { invoke } from "@tauri-apps/api/core";

export type Settings = { dodo: boolean; cursor: boolean; shortcut: string; tone: Tone };
export type Tone = "mint" | "sky" | "peach" | "stone";
export type AppState = {
  settings: Settings;
  problem: { reset: string[]; kept: string | null };
  shortcut_ok: boolean;
  version: string;
  data_dir: string;
};
/** What the Rust core tells Dodo about the agent (decision D-022). Later milestones add thinking, acting, waiting, done. */
export type Mood = "idle" | "listening" | "stopped";

/** Why talking to the provider failed (src-tauri/src/gateway/mod.rs, `Kind`). */
export type Problem = "key" | "account" | "no_credit" | "limit" | "busy" | "network" | "silent" | "model_unavailable" | "too_long" | "cut_short" | "declined" | "rejected" | "unexpected" | "stopped";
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
export const dodoLayout = (width: number, height: number, panel: boolean) => invoke<void>("dodo_layout", { width, height, panel });

export const providerState = () => invoke<Provider>("provider_state");
export const providerSaveKey = (key: string) => invoke<Provider>("provider_save_key", { key });
export const providerRemoveKey = () => invoke<Provider>("provider_remove_key");
export const providerSetModel = (model: string) => invoke<Provider>("provider_set_model", { model });
export const providerTest = () => invoke<Provider>("provider_test");
export const providerStop = () => invoke<void>("provider_stop");
export const providerPage = (page: "keys" | "billing") => invoke<void>("provider_page", { page });

/** Names people see for settings keys. */
export const settingNames: Record<string, string> = { dodo: "Show Dodo", cursor: "Agent cursor", shortcut: "Shortcut", tone: "Dodo's colour" };
