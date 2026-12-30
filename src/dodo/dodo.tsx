import { StrictMode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import "../styles/pilot.css";
import "./dodo.css";
import { appState, dodoLayout, onEsc, taskDismiss, taskStop, taskView, type AppState, type Mood, type Said, type Task } from "../shared/api";
import { ended, faceOf, Panel, waits, word } from "./panel";
import { Character, Face, pack } from "./view";

const CAPSULE = { width: 240, height: 72 };
const PANEL = { width: 360, gap: 8 };

function Dodo() {
  const [state, setState] = useState<AppState | null>(null);
  const [mood, setMood] = useState<Mood>("idle");
  const [open, setOpen] = useState(false);
  /** How often the person has asked for the panel's keyboard since it opened. 0: it came up by itself and has none (D-058). */
  const [keys, setKeys] = useState(0);
  const [task, setTask] = useState<Task | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const [read, setRead] = useState(0);
  const [height, setHeight] = useState(0);
  const box = useRef<HTMLDivElement>(null);

  const ask = () => { setOpen(true); setKeys((n) => n + 1); };
  const hide = () => {
    setOpen(false);
    setKeys(0);
    setSaid(null);
    if (task && ended(task)) taskDismiss();
  };
  const now = useRef({ hide, task });
  now.current = { hide, task };

  useEffect(() => {
    appState().then(setState);
    let asked = 0;
    const look = () => {
      const n = ++asked;
      taskView().then((t) => { if (n === asked) { setTask(t); setRead(performance.now()); } }); // an older answer can arrive later
    };
    look();
    const subs = [
      listen<AppState>("settings", (e) => setState(e.payload)),
      listen<Mood>("assistant://state", (e) => setMood(e.payload)),
      listen("task", look),
      listen<Said>("voice://said", (e) => { setSaid(e.payload); setOpen(true); }),
      listen("dodo://open-panel", ask),
      listen("dodo://close-panel", () => now.current.hide()),
    ];
    return () => subs.forEach((s) => s.then((f) => f()));
  }, []);
  // The panel comes up by itself, without the keyboard, when something needs the person or a task has ended.
  useEffect(() => {
    if (task && task.state !== "cancelled" && (waits(task) || ended(task))) setOpen(true);
  }, [task?.state, task?.card]);
  const listening = mood === "listening" && !!state?.voice;
  useEffect(() => { if (listening) { setOpen(true); setSaid(null); } }, [listening]);
  const running = !!task && !ended(task);
  useEffect(() => setSaid(null), [task?.state, task?.card]);
  useEffect(() => {
    if (running) return onEsc(() => taskStop(), () => now.current.hide());
    const esc = (e: KeyboardEvent) => e.key === "Escape" && !e.repeat && now.current.hide();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [running]);

  const shown = state?.settings.dodo ?? true;
  const tone = state?.settings.tone ?? "mint";
  const rest = shown ? { width: pack.width, height: pack.height } : CAPSULE;
  useLayoutEffect(() => {
    if (!open || !box.current) return;
    const o = new ResizeObserver(() => setHeight(Math.ceil(box.current?.offsetHeight ?? 0)));
    o.observe(box.current);
    return () => o.disconnect();
  }, [open, state === null]);
  const size = open ? { width: Math.max(PANEL.width, rest.width), height: height + PANEL.gap + rest.height } : rest;
  const took = useRef(0);
  useLayoutEffect(() => {
    if (!state || (open && !height)) return;
    dodoLayout(size.width, size.height, open && keys > 0, open && keys > took.current);
    took.current = keys;
  }, [state === null, size.width, size.height, open, keys]);
  if (!state) return null;
  const [says] = word(task, mood);
  const face = faceOf(task, mood);

  return (
    <div className="dodo-root" style={{ width: size.width }}>
      {open && (
        <div ref={box} className="p-box" style={{ maxHeight: Math.min(560, screen.availHeight - rest.height - PANEL.gap - 24) }}>
          <Panel state={state} task={task} read={read} said={said} mood={mood} keys={keys} onHide={hide} take={() => setKeys((n) => n || 1)} />
        </div>
      )}
      <div className="dodo-rest">
        <span className="sr-only" aria-live="polite">{says}{task && waits(task) ? `. ${task.ask?.title || (task.state === "question" ? task.note : "")}` : ""}</span>
        {shown ? (
          <button className="dodo-character" aria-label="Dodo. Open the panel" aria-expanded={open} onClick={() => (open ? hide() : ask())}>
            <Character mood={face} tone={tone} />
          </button>
        ) : (
          <button className="capsule" aria-label={`EsyPilot, ${says}. Open the panel`} aria-expanded={open} onClick={() => (open ? hide() : ask())}>
            <Face mood={face} tone={tone} size={44} />
            <span><b>EsyPilot</b><small>{says}</small></span>
          </button>
        )}
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><Dodo /></StrictMode>);
