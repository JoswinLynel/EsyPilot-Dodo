import { StrictMode, useEffect, useRef, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { emit, listen } from "@tauri-apps/api/event";
import "../styles/pilot.css";
import "./main.css";
import { appState, cursorDemo, gmailState, onEsc, permitsList, permitsRemove, providerState, saveSettings, settingNames, taskStop, type AppState, type Gmail, type Grant, type Provider, type Settings, type Tone } from "../shared/api";
import { tones } from "../dodo/character";
import { Character, pack } from "../dodo/view";
import { GmailCard } from "./gmail";
import { ProviderCard, providerStatus } from "./provider";

type Page = "home" | "tasks" | "insights" | "dodo" | "settings" | "help";
const pages: { id: Page; label: string; icon: string }[] = [
  { id: "home", label: "Home", icon: "i-home" },
  { id: "tasks", label: "Tasks", icon: "i-tasks" },
  { id: "insights", label: "Insights", icon: "i-insights" },
  { id: "dodo", label: "Dodo", icon: "i-dodo" },
];

function Icon({ id }: { id: string }) {
  return <svg className="icon" aria-hidden="true"><use href={`#${id}`} /></svg>;
}

const greeting = (h = new Date().getHours()) => (h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening");
const today = () => new Date().toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
const keys = (shortcut: string) => shortcut.split("+").map((k) => <kbd key={k}>{k}</kbd>);

/** Dodo's world: the one rich moment on a page. */
function Field({ tone, children }: { tone: Tone; children?: ReactNode }) {
  return (
    <section className="field" aria-label="Ask EsyPilot">
      <svg className="hills" viewBox="0 0 954 264" preserveAspectRatio="none" aria-hidden="true">
        <path d="M0 176 C170 130 320 160 470 150 C640 138 760 100 954 124 L954 264 L0 264 Z" fill="#d4edc6" />
        <path d="M0 212 C190 180 360 204 540 190 C700 178 820 160 954 174 L954 264 L0 264 Z" fill="#b9e0a4" />
        <path d="M420 264 C560 226 680 212 790 216 C880 220 930 232 954 240 L954 264 Z" fill="#9fd389" />
      </svg>
      <div className="field-dodo"><Character mood="idle" tone={tone} scale={160 / pack.width} /></div>
      {children}
    </section>
  );
}

function Empty({ title, children }: { title: string; children: string }) {
  return (
    <div className="empty">
      <p className="empty-title">{title}</p>
      <p className="small">{children}</p>
    </div>
  );
}

function Switch({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return <button className="switch" role="switch" aria-checked={checked} aria-label={label} onClick={() => onChange(!checked)} />;
}

function Head({ title, sub, children }: { title: string; sub?: string; children?: ReactNode }) {
  return (
    <header className="head">
      <div><h1 className="title">{title}</h1>{sub && <p className="sub">{sub}</p>}</div>
      {children}
    </header>
  );
}

function DodoControls({ s, change }: { s: Settings; change: (n: Partial<Settings>) => void }) {
  return (
    <>
      <div className="row">
        <div className="preview"><Character mood="idle" tone={s.tone} scale={56 / pack.width} /></div>
        <div className="row-text">Show Dodo<span className="small">Dodo sits at the bottom right and shows what EsyPilot is doing. Off, a small capsule takes its place. EsyPilot works the same either way.</span></div>
        <Switch label="Show Dodo" checked={s.dodo} onChange={(v) => change({ dodo: v })} />
      </div>
      <div className="row">
        <div className="row-text" id="tone-label">Colour</div>
        <div className="swatches" role="radiogroup" aria-labelledby="tone-label">
          {tones.map((t) => {
            const [top, bottom] = pack.swatch(t.id);
            return (
              <button key={t.id} className="swatch" role="radio" aria-checked={s.tone === t.id} aria-label={t.name} title={t.name}
                style={{ background: `linear-gradient(${top}, ${bottom})` }} onClick={() => change({ tone: t.id })} />
            );
          })}
        </div>
      </div>
    </>
  );
}

/** Records a new shortcut from the keys pressed. EsyPilot registers it before saving, so a taken one is refused. */
function ShortcutPicker({ shortcut, ok, save, retry }: { shortcut: string; ok: boolean; save: (shortcut: string) => Promise<unknown>; retry: () => void }) {
  const [recording, setRecording] = useState(false);
  const [message, setMessage] = useState("");
  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (["Control", "Alt", "Shift", "Meta", "OS", "AltGraph"].includes(e.key)) return;
      if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.metaKey) { setRecording(false); setMessage(""); return; }
      if (e.getModifierState("AltGraph")) { setMessage("That is AltGr, which types characters on many keyboards. Choose another."); return; }
      if (!e.ctrlKey && !e.altKey && !e.metaKey) { setMessage("Use Ctrl, Alt or Win with a key, so ordinary typing keeps working."); return; }
      const mods = [e.ctrlKey && "Ctrl", e.metaKey && "Win", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
      setRecording(false);
      save([...mods, e.code.replace(/^(Key|Digit)/, "")].join("+")).then(() => setMessage(""), (err) => setMessage(String(err)));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording]);
  return (
    <>
      <div className="row">
        <div className="row-text">Hold to talk, tap to type<span className="small">Works in any app. Your voice is turned into text on this PC and not kept.</span></div>
        <div className="row-actions stack">
          {recording ? <span className="small" role="status">Press the new keys, or Esc to cancel</span> : <span className="keys" aria-label={`Shortcut ${shortcut}`}>{keys(shortcut)}</span>}
          <button className="btn" onClick={() => { setMessage(""); setRecording(!recording); }}>{recording ? "Cancel" : "Change"}</button>
        </div>
      </div>
      {recording && <p className="small hint">If nothing appears when you press them, another app is using those keys.</p>}
      {message && <p className="warn" role="alert"><span className="dot careful" aria-hidden="true" />{message}</p>}
      {!ok && !message && (
        <p className="warn"><span className="dot careful" aria-hidden="true" />Another app already uses {shortcut}, so it does nothing. Change it, or close that app and try again.
          <button className="btn" onClick={retry}>Try again</button></p>
      )}
    </>
  );
}

const since = (ms: number) => {
  const d = new Date(ms);
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
};

/** What the person allowed for good. Removing it asks again next time, so it needs no question of its own. */
function Allowed() {
  const [all, setAll] = useState<Grant[] | null>(null);
  const [error, setError] = useState("");
  const apps = useRef<HTMLHeadingElement>(null), folders = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const load = () => { permitsList().then(setAll, (e) => setError(String(e))); };
    load();
    window.addEventListener("focus", load); // a task may have added one meanwhile
    return () => window.removeEventListener("focus", load);
  }, []);
  const card = (kind: Grant["kind"], title: string, head: typeof apps, lead: string, none: string, how: string, end?: ReactNode) => {
    const list = all?.filter((g) => g.kind === kind) ?? [];
    const remove = (g: Grant) => { setError(""); permitsRemove(g).then((l) => { setAll(l); head.current?.focus(); }, (e) => setError(String(e))); };
    return (
      <section className="card" aria-label={title}>
        <div className="card-head"><h2 className="card-title" tabIndex={-1} ref={head}>{title}</h2></div>
        {list.length > 0 && <p className="small card-lead">{lead}</p>}
        {list.map((g) => (
          <div className="row" key={g.id}>
            <div className="row-text">{g.name}<span className="small">{g.id === g.name ? "Since" : `${g.id}, since`} {since(g.since_ms)}</span></div>
            <button className="btn" aria-label={`Remove ${g.name}`} onClick={() => remove(g)}>Remove</button>
          </div>
        ))}
        {all && list.length === 0 && <Empty title={none}>{how}</Empty>}
        {end}
      </section>
    );
  };
  return (
    <>
      {error && <div className="banner" role="alert"><Icon id="i-alert" /><p>{error}</p></div>}
      <div className="grid">
        {card("app", "Allowed apps", apps, "EsyPilot uses these without asking. What their windows show is sent to Google during a task.", "No apps yet", "When a task needs an app, EsyPilot asks. If you choose Always, the app is listed here.",
          <p className="small never">Never used, even if you ask: password managers, banking and payment apps, terminals, and programs run as administrator.</p>)}
        {card("folder", "Allowed folders", folders, "EsyPilot looks in these without asking. File names are sent to Google during a task.", "No folders yet", "When a task needs to look in a folder, EsyPilot asks. If you choose Always, the folder is listed here.")}
      </div>
    </>
  );
}

function App() {
  const [page, setPage] = useState<Page>("home");
  const [state, setState] = useState<AppState | null>(null);
  const [error, setError] = useState("");
  const [provider, setProvider] = useState<Provider | null>(null);
  const [gmail, setGmail] = useState<Gmail | null>(null);
  const [goTo, setGoTo] = useState({ card: "", n: 0 });
  const openCard = (card: "ai" | "email") => { setPage("settings"); setGoTo((g) => ({ card, n: g.n + 1 })); };
  const openProvider = () => openCard("ai");
  useEffect(() => { if (goTo.n) document.getElementById(goTo.card)?.focus(); }, [goTo, !!provider && !!state && !!gmail]);
  useEffect(() => {
    appState().then(setState);
    providerState().then(setProvider);
    gmailState().then(setGmail);
    const un: Promise<() => void>[] = [listen<AppState>("settings", (e) => setState(e.payload)), listen<Provider>("provider", (e) => setProvider(e.payload)), listen<Gmail>("gmail", (e) => setGmail(e.payload))];
    // The panel can send the person here: as the address of a new window, or as a message to an open one.
    const go = (place: string) => { if (place === "key") openProvider(); else if (place === "email") openCard("email"); else if (place === "settings") setPage("settings"); };
    go(location.hash.slice(1));
    un.push(listen<string>("go", (e) => go(e.payload)));
    return () => un.forEach((u) => u.then((f) => f()));
  }, []);
  useEffect(() => onEsc(() => taskStop()), []);
  const ai = providerStatus(provider);
  const change = (next: Partial<Settings>) => {
    if (!state) return;
    setError("");
    saveSettings({ ...state.settings, ...next }).then(setState, (e) => setError(String(e)));
  };
  const preview = () => { setError(""); cursorDemo().catch((e) => setError(String(e))); };
  const s = state?.settings;
  const problem = state?.problem;
  const nav = (id: Page, label: string, icon: string) => (
    <button key={id} className="nav" aria-current={page === id ? "page" : undefined} onClick={() => setPage(id)}>
      <Icon id={icon} />{label}
    </button>
  );
  return (
    <div className="shell">
      <nav className="side glass" aria-label="Sections">
        <span className="wordmark">EsyPilot</span>
        {pages.map((p) => nav(p.id, p.label, p.icon))}
        <span className="side-gap" />
        {nav("help", "Help", "i-help")}
        {nav("settings", "Settings", "i-settings")}
        <button className="side-status" onClick={openProvider}>
          <span className={`dot ${ai.careful ? "careful" : ""}`} aria-hidden="true" />{ai.text}<Icon id="i-next" />
        </button>
      </nav>

      <main className="main">
        <div className="page">
          {(problem?.kept || (problem?.reset.length ?? 0) > 0) && (
            <div className="banner" role="status">
              <Icon id="i-alert" />
              <p>
                {problem?.kept
                  ? `EsyPilot’s database could not be read, so it started a new one. The old one is kept as ${problem.kept}.`
                  : `Some settings could not be read and went back to their defaults: ${problem?.reset.map((k) => settingNames[k] ?? k).join(", ")}.`}
              </p>
            </div>
          )}
          {error && <div className="banner" role="alert"><Icon id="i-alert" /><p>{error}</p></div>}
          {s && state && !state.shortcut_ok && page !== "settings" && (
            <div className="banner" role="alert">
              <Icon id="i-alert" />
              <p>Your shortcut {s.shortcut} does nothing: another app already uses it.</p>
              <button className="btn" onClick={() => setPage("settings")}>Change shortcut</button>
            </div>
          )}

          {page === "home" && s && (
            <>
              <Head title={greeting()} sub={today()} />
              <Field tone={s.tone}>
                <div className="field-text">
                  <h2>Ask once. See every step.</h2>
                  <p>EsyPilot works in your apps while you watch, and asks before anything that can’t be undone.</p>
                </div>
                {provider?.ready ? (
                  <button className="ask glass" onClick={() => emit("dodo://open-panel")}>
                    <span className="ask-text">Type a task</span>
                    <span className="keys" aria-label={`Shortcut ${s.shortcut}`}>{keys(s.shortcut)}</span>
                  </button>
                ) : (
                  <div className="ask glass">
                    <span className="ask-text">Set up AI to get started</span>
                    <button className="btn primary" onClick={openProvider}>{ai.text}</button>
                  </div>
                )}
              </Field>
              <section className="card" aria-labelledby="recent">
                <div className="card-head"><h2 id="recent" className="card-title">Recent tasks</h2></div>
                <Empty title="Past tasks are not listed yet">The panel by Dodo shows the task you are running and how it ended. This list comes in a later version.</Empty>
              </section>
            </>
          )}

          {page === "tasks" && (
            <>
              <Head title="Tasks" />
              <section className="card"><Empty title="Past tasks are not listed yet">EsyPilot keeps each task’s steps and approvals on this PC for 30 days. A later version shows them here.</Empty></section>
            </>
          )}

          {page === "insights" && (
            <>
              <Head title="Insights" />
              <section className="card"><Empty title="Nothing is counted here yet">A later version shows tasks done and time saved. The AI tokens used this month are in Settings.</Empty></section>
            </>
          )}

          {page === "dodo" && s && (
            <>
              <Head title="Dodo" sub="Your desktop companion" />
              <Field tone={s.tone}>
                <div className="field-text">
                  <h2>Click Dodo to talk to it</h2>
                  <p>Or tap {s.shortcut} to type, and hold it to talk. Dodo shows what EsyPilot is doing and never acts by itself.</p>
                </div>
              </Field>
              <section className="card"><DodoControls s={s} change={change} /></section>
              <p className="small">This Dodo is a placeholder drawn in code. The finished character, its activities and its outfits replace it without changing anything else.</p>
            </>
          )}

          {page === "settings" && s && state && (
            <>
              <Head title="Settings" />
              {provider && <ProviderCard p={provider} set={setProvider} />}
              {gmail && <GmailCard g={gmail} set={setGmail} />}
              <Allowed />
              <div className="grid">
                <section className="card" aria-label="Dodo"><div className="card-head"><h2 className="card-title">Dodo</h2></div><DodoControls s={s} change={change} /></section>
                <section className="card" aria-label="Voice">
                  <div className="card-head"><h2 className="card-title">Voice</h2></div>
                  <ShortcutPicker shortcut={s.shortcut} ok={state.shortcut_ok} retry={() => change({})}
                    save={(shortcut) => saveSettings({ ...s, shortcut }).then(setState)} />
                  <div className="row">
                    <div className="row-text">Spoken replies<span className="small">Says one short sentence when a task ends or needs you.</span></div>
                    <Switch label="Spoken replies" checked={s.speak} onChange={(v) => change({ speak: v })} />
                  </div>
                </section>
                <section className="card" aria-label="Agent cursor">
                  <div className="card-head"><h2 className="card-title">Agent cursor</h2></div>
                  <div className="row">
                    <div className="row-text">Show where EsyPilot acts<span className="small">A green arrow moves to each control EsyPilot uses. It is not your mouse pointer.</span></div>
                    <div className="row-actions">
                      <button className="btn" onClick={preview} disabled={!s.cursor}>Preview</button>
                      <Switch label="Show where EsyPilot acts" checked={s.cursor} onChange={(v) => change({ cursor: v })} />
                    </div>
                  </div>
                </section>
                <section className="card" aria-label="Your data">
                  <div className="card-head"><h2 className="card-title">Your data</h2></div>
                  <div className="row">
                    <div className="row-text">Kept on this PC only<span className="small">Settings, history and logs. API keys go in Windows Credential Manager, never here.</span><span className="path">{state.data_dir}</span></div>
                  </div>
                </section>
                <section className="card" aria-label="About">
                  <div className="card-head"><h2 className="card-title">About</h2></div>
                  <div className="row"><div className="row-text">Version</div><span className="small num">{state.version}</span></div>
                </section>
              </div>
            </>
          )}

          {page === "help" && s && (
            <>
              <Head title="Help" />
              <section className="card help">
                <p>{keys(s.shortcut)} held: talk to EsyPilot. Tapped: type to it.</p>
                <p><kbd>Esc</kbd> twice: stop whatever EsyPilot is doing, wherever you are.</p>
                <p className="small">Closing this window keeps EsyPilot in the tray, so the shortcut keeps working. Quit it from the tray icon.</p>
              </section>
            </>
          )}
        </div>
      </main>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><Icons /><App /></StrictMode>);

function Icons() {
  return (
    <svg className="sr-only" aria-hidden="true" focusable="false"><defs>
      <symbol id="i-home" viewBox="0 0 24 24"><path d="M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z" /></symbol>
      <symbol id="i-tasks" viewBox="0 0 24 24"><path d="M4 6l1.5 1.5L8 5M4 12l1.5 1.5L8 11M4 18l1.5 1.5L8 17M11 6h9M11 12h9M11 18h9" /></symbol>
      <symbol id="i-insights" viewBox="0 0 24 24"><path d="M5 20v-8M10 20V6M15 20v-9M20 20V4" /></symbol>
      <symbol id="i-dodo" viewBox="0 0 24 24"><path d="M5 19c0-7 3-13 7-13s7 6 7 13z" /><path d="M10 13h.01M14 13h.01" /></symbol>
      <symbol id="i-help" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" /><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5V14M12 17h.01" /></symbol>
      <symbol id="i-settings" viewBox="0 0 24 24"><path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" /></symbol>
      <symbol id="i-next" viewBox="0 0 24 24"><path d="M9 6l6 6-6 6" /></symbol>
      <symbol id="i-alert" viewBox="0 0 24 24"><path d="M12 3.5l9 16H3z" /><path d="M12 10v4M12 17v.01" /></symbol>
    </defs></svg>
  );
}
