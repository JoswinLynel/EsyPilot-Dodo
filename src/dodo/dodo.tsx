import { StrictMode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import "../styles/pilot.css";
import "./dodo.css";
import { appState, dodoLayout, type AppState, type Mood, type Tone } from "../shared/api";
import { Character, Face, pack } from "./view";

const CAPSULE = { width: 240, height: 72 };
const PANEL = { width: 360, height: 440, gap: 8 };
const moodWords: Record<Mood, string> = { idle: "Ready", listening: "Listening", stopped: "Stopped" };

function Panel({ tone, mood, onClose }: { tone: Tone; mood: Mood; onClose: () => void }) {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => field.current?.focus(), []);
  return (
    <section className="panel" aria-label="Dodo">
      <header className="panel-head">
        <Face mood={mood} tone={tone} size={36} />
        <div className="panel-name"><b>Dodo</b><span className="small">{moodWords[mood]}</span></div>
        <button className="close" aria-label="Close" onClick={onClose}>
          <svg className="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
        </button>
      </header>
      <div className="panel-body">
        <b>Nothing running</b>
        <p>When you ask for a task, each step shows here as it is done, and Dodo asks before anything that can’t be undone.</p>
      </div>
      <form className="composer" onSubmit={(e) => e.preventDefault()}>
        <input ref={field} placeholder="Type a task" aria-label="Task" />
        <button className="btn primary round" disabled aria-label="Send" title="Tasks arrive in a later milestone">
          <svg className="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5M6 11l6-6 6 6" /></svg>
        </button>
      </form>
      <p className="small panel-note">Tasks arrive in a later milestone of this build.</p>
    </section>
  );
}

function Dodo() {
  const [state, setState] = useState<AppState | null>(null);
  const [mood, setMood] = useState<Mood>("idle");
  const [open, setOpen] = useState(false);
  useEffect(() => {
    appState().then(setState);
    const subs = [
      listen<AppState>("settings", (e) => setState(e.payload)),
      listen<Mood>("assistant://state", (e) => setMood(e.payload)),
      listen("dodo://open-panel", () => setOpen(true)),
      listen("dodo://close-panel", () => setOpen(false)),
    ];
    return () => subs.forEach((s) => s.then((f) => f()));
  }, []);
  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, []);

  const shown = state?.settings.dodo ?? true;
  const tone = state?.settings.tone ?? "mint";
  const rest = shown ? { width: pack.width, height: pack.height } : CAPSULE;
  const size = open ? { width: Math.max(PANEL.width, rest.width), height: PANEL.height + PANEL.gap + rest.height } : rest;
  useLayoutEffect(() => {
    if (state) dodoLayout(size.width, size.height, open);
  }, [state === null, size.width, size.height, open]);
  if (!state) return null;

  return (
    <div className="dodo-root" style={{ width: size.width, height: size.height }}>
      {open && <Panel tone={tone} mood={mood} onClose={() => setOpen(false)} />}
      <div className="dodo-rest">
        <span className="sr-only" aria-live="polite">{moodWords[mood]}</span>
        {shown ? (
          <button className="dodo-character" aria-label="Dodo. Open the panel" aria-expanded={open} onClick={() => setOpen(!open)}>
            <Character mood={mood} tone={tone} />
          </button>
        ) : (
          <button className="capsule" aria-label={`EsyPilot, ${moodWords[mood]}. Open the panel`} aria-expanded={open} onClick={() => setOpen(!open)}>
            <Face mood={mood} tone={tone} size={44} />
            <span><b>EsyPilot</b><small>{moodWords[mood]}</small></span>
          </button>
        )}
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><Dodo /></StrictMode>);
