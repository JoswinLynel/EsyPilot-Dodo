import { Fragment, useEffect, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { panelOpen, taskAnswer, taskPause, taskStart, taskStop, type AppState, type Card, type Letter, type Mood, type Said, type Step, type Task } from "../shared/api";
import { Face } from "./view";

export const ended = (t: Task) => ["done", "failed", "cancelled", "interrupted"].includes(t.state);
export const waits = (t: Task) => t.state === "question" || t.state === "approval" || t.state === "paused";
const saidNo = (t: Task) => t.steps.at(-1)?.state === "said no";

/** The state in words, and whether it carries the amber dot. */
export function word(t: Task | null, mood: Mood): [string, boolean] {
  if (mood === "listening") return ["Listening", false];
  if (mood === "hearing") return ["One moment", false];
  if (!t) return [mood === "stopped" ? "Stopped" : "Ready", false];
  if (t.sending) return ["Sending", false];
  if (t.stopping) return ["Stopping", false];
  if (t.pausing) return ["Pausing", false];
  switch (t.state) {
    case "understanding": return ["Starting", false];
    case "question": return ["Needs an answer", true];
    case "approval": return ["Needs your OK", true];
    case "paused": return [t.ask?.needs_you ? "Needs you" : "Paused", true];
    case "done": return ["Done", false];
    case "failed": return [t.unsure ? "Not confirmed" : "Not finished", true];
    case "cancelled": return ["Stopped", false];
    case "interrupted": return ["Interrupted", true];
    default: return ["Working", false];
  }
}

/** Listening, speaking and Esc twice come first, then what the task is doing. */
export function faceOf(t: Task | null, mood: Mood): Mood {
  if (mood !== "idle" || !t) return mood;
  switch (t.state) {
    case "question": case "approval": return "waiting";
    case "paused": return t.ask?.needs_you ? "waiting" : "stopped";
    case "acting": case "checking": return "working";
    case "done": return "done";
    case "failed": case "interrupted": return "problem";
    case "cancelled": return "stopped";
    default: return "thinking";
  }
}

const clock = (ms: number) => {
  const s = Math.floor(ms / 1000), two = (n: number) => String(n).padStart(2, "0");
  return s < 3600 ? `${Math.floor(s / 60)}:${two(s % 60)}` : `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
};
const when = (ms: number) => {
  const d = new Date(ms), time = d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  return `${d.toDateString() === new Date().toDateString() ? "Today" : d.toLocaleDateString("en-GB", { day: "numeric", month: "long" })} at ${time}`;
};

/** The small line under the state. `gone`: how long ago the view was read. */
function under(t: Task, gone: number) {
  if (t.state === "interrupted") return t.closed_ms ? when(t.closed_ms) : "Before EsyPilot was started again";
  if (ended(t)) {
    const n = t.steps.filter((s) => s.state !== "said no" && s.state !== "not started" && s.what !== KEPT).length;
    return `${clock(t.work_ms)}, ${n === 0 ? "no steps" : n === 1 ? "1 step" : `${n} steps`}`;
  }
  if (t.state === "paused" && !t.ask?.needs_you) return `${clock(t.work_ms)} so far`;
  if (waits(t)) return `Waiting for you, ${clock(t.here_ms + gone)}`;
  return `${t.place ? `${t.place}, ` : ""}${clock(t.work_ms + gone)}`;
}

function Svg({ d }: { d: string }) {
  return <svg className="icon" viewBox="0 0 24 24" aria-hidden="true"><path d={d} /></svg>;
}

type Mark = { kind: "" | "now" | "ask" | "no" | "wait"; text: string; note?: string };
/** The engine's name for this step (src-tauri/src/agent/email.rs): what the person sees is the email that did not go out. */
const KEPT = "Keep the email as a draft";
const spoken = { "": ", done", now: ", happening now", ask: ", needs you", no: "", wait: ", not yet" };

function mark(s: Step, t: Task): Mark {
  switch (s.state) {
    case "done": return s.what === KEPT ? { kind: "wait", text: "Send the email", note: "You kept it as a draft" } : { kind: "", text: s.what };
    case "acting": return { kind: "now", text: s.what };
    case "failed": return { kind: "no", text: s.what, note: s.failed > 1 ? `Did not work, tried ${s.failed === 2 ? "twice" : `${s.failed} times`}` : "Did not work" };
    case "stopped": return { kind: "no", text: s.what, note: "Stopped part-way" };
    case "not confirmed": return { kind: "no", text: s.what, note: "Not confirmed" };
    case "unknown": return { kind: "no", text: s.what, note: "Result unknown" };
    case "said no": return { kind: "wait", text: s.what, note: "You said no" };
    case "not started": return t.state === "paused" && t.ask?.needs_you ? { kind: "ask", text: s.what } : { kind: "wait", text: s.what, note: "Not started" };
  }
}

/** What was done comes from the engine; what is still to do is the model's plan and never carries a filled dot. */
function trail(t: Task): Mark[] {
  // A step that was tried again shows once, with how it went the last time.
  const done = t.steps.filter((s, i) => s.state !== "not started" || t.steps[i + 1]?.what !== s.what).map((s) => mark(s, t));
  if (ended(t)) return done;
  const plan = t.plan.map((text) => ({ kind: "wait" as const, text }));
  const busy = done.at(-1)?.kind === "now";
  if (t.state === "approval") {
    const same = t.steps.at(-1); // Google asked before it did this step, so it is on the card again
    return [...(same?.state === "not started" && same.what === t.ask?.kept ? done.slice(0, -1) : done), { kind: "ask", text: t.ask?.kept ?? "" }];
  }
  if (t.state === "question" && t.ask && done.length) return [...done.slice(0, -1), { kind: "ask", text: done.at(-1)!.text }];
  if (t.state === "question") return plan.length ? [...done, { ...plan[0], kind: "ask" }] : done;
  if (t.state === "paused") return t.ask?.title && done.at(-1)?.kind ? done : [...done, ...plan];
  return busy ? [...done, ...plan.slice(1).filter((p) => p.text !== done.at(-1)!.text)] : plan.length ? [...done, { ...plan[0], kind: "now" }, ...plan.slice(1)] : done;
}

/** `keep`: how many of the done steps stay in view. 0: none at all, also not the one the card is about. */
function Steps({ marks, keep }: { marks: Mark[]; keep: number }) {
  const [all, setAll] = useState(false);
  const done = marks.filter((m) => m.kind !== "wait" || m.note).length;
  const hide = all ? 0 : !keep ? marks.length : done <= keep + 1 ? 0 : done - keep;
  const earlier = keep ? hide : done - 1;
  if (!marks.length || (hide && !earlier)) return null;
  return (
    <ol className="steps" aria-label="Steps">
      {hide > 0 && <li className="more"><button onClick={() => setAll(true)}>Show {earlier} earlier {earlier === 1 ? "step" : "steps"}</button></li>}
      {marks.slice(hide).map((m, i) => (
        <li key={hide + i} className={m.kind}>{m.text}<span className="sr-only">{m.note ? ", " : spoken[m.kind]}</span>{m.note && <span className="small">{m.note}</span>}</li>
      ))}
    </ol>
  );
}

/** A text field with Send. `off`: why nothing can be sent yet; Settings is where to change that. */
function Type({ label, start = "", send, off, take }: { label: string; start?: string; send: (text: string) => Promise<unknown>; off?: string; take: () => void }) {
  const [text, setText] = useState(start);
  const [wrong, setWrong] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!off && text.trim()) send(text.trim()).catch((x) => setWrong(String(x)));
  };
  return (
    <>
      <form className="type" onSubmit={submit}>
        <input data-field value={text} placeholder={label} aria-label={label} maxLength={4000} onPointerDown={take} onChange={(e) => { setText(e.target.value); setWrong(""); }} />
        <button className="p-send" aria-label="Send" disabled={!!off || !text.trim()}><Svg d="M12 19V5M6 11l6-6 6 6" /></button>
      </form>
      {(off || wrong) && <p className="small type-note" role={wrong ? "alert" : undefined}>{wrong || off}{off && !wrong && <> <button type="button" className="link" onClick={() => panelOpen("key")}>Open Settings</button></>}</p>}
    </>
  );
}

/** Buttons that count only once they have been up for a moment: a double click on the last card must not answer this one. */
function useAnswer(n: number) {
  const since = useRef(performance.now());
  return (said: "yes" | "always" | "no" | "pick", which?: number) => () => { if (performance.now() - since.current > 500) taskAnswer(n, said, which === undefined ? "" : String(which)); };
}

/** `change`: the way to say what is wrong with an email. `more`: opens Google's other choices. */
function Answers({ card, n, change, more, open }: { card: Card; n: number; change: () => void; more: () => void; open: boolean }) {
  const say = useAnswer(n);
  const yes = <button className="btn primary" onClick={say("yes")}>{card.yes}</button>;
  return (
    <div className="dock-actions">
      {!card.mail && card.picks.length ? <span className="split">{yes}<button className="btn primary" aria-label="More choices from Google" aria-expanded={open} onClick={more}><Svg d="M6 9l6 6 6-6" /></button></span> : yes}
      {card.permission && <button className="btn" onClick={say("always")}>Always</button>}
      {card.mail && <><button className="btn" onClick={change}>Change</button>{card.picks.map(([name], i) => <button key={i} className="btn" onClick={say("pick", i)}>{name}</button>)}</>}
      {card.no && <button className="btn" onClick={say("no")}>{card.no}</button>}
    </div>
  );
}

function Picks({ card, n, arrow }: { card: Card; n: number; arrow?: boolean }) {
  const say = useAnswer(n);
  if (!card.picks.length) return null;
  return (
    <ul className="picks">
      {card.picks.map(([name, below], i) => (
        <li key={i}><button className="pick" onClick={say("pick", i)}><span className="pick-text"><b>{name || below}</b>{name && below && <span>{below}</span>}</span>{arrow && <Svg d="M9 6l6 6-6 6" />}</button></li>
      ))}
    </ul>
  );
}

/** Whether a box holds more than it shows. */
function useMore<T extends HTMLElement>(what: unknown) {
  const box = useRef<T>(null);
  const [more, setMore] = useState(false);
  useLayoutEffect(() => setMore(box.current!.scrollHeight > box.current!.clientHeight + 1), [what]);
  return [box, more] as const;
}

const size = (bytes: number) => bytes < 1e6 ? `${Math.max(1, Math.round(bytes / 1e3))} KB` : `${(bytes / 1e6).toFixed(1)} MB`;

/** The email, whole and exactly as it goes out: nothing in it is a link, a picture or formatting. */
function Mail({ m, why }: { m: Letter; why: string }) {
  const [box, more] = useMore<HTMLDivElement>(m);
  const people = (all: [string, string][]) => <dd>{all.map(([name, address], i) => <Fragment key={i}><span className="who">{name || address}</span>{name && <span className="addr">{address}</span>}</Fragment>)}</dd>;
  return (
    <>
      <div className="mail" ref={box} role="group" tabIndex={more ? 0 : undefined} aria-label={more ? "The email, scrolls" : "The email"}>
        <dl>
          <dt>From</dt><dd>{m.from}</dd>
          <dt>To</dt>{people(m.to)}
          {m.cc.length > 0 && <><dt>Copy</dt>{people(m.cc)}</>}
          <dt>Subject</dt><dd>{m.subject}</dd>
          {m.files.length > 0 && <><dt>{m.files.length === 1 ? "File" : "Files"}</dt><dd>{m.files.map(([name, bytes], i) => <span key={i}>{name}, {size(bytes)}</span>)}</dd></>}
        </dl>
        <div className="letter">{m.text}</div>
      </div>
      <p className="small">{more && "Scroll to read all of it. "}{why}</p>
    </>
  );
}

/** Text of an app's window, whole. It scrolls, also by keyboard, and the line under it says so if there is more. */
function Holds({ holds, why }: { holds: [string, string][]; why: string }) {
  const [box, more] = useMore<HTMLDListElement>(holds);
  return (
    <>
      <dl className="holds" ref={box} tabIndex={more ? 0 : undefined} aria-label={more ? "What the window holds, scrolls" : undefined}>
        {holds.map(([name, text], i) => <div key={i}><dt>{name}</dt><dd>{text}</dd></div>)}
      </dl>
      <p className="small">{more ? `Scroll to read all of it. ${why.replace(/^Read from the window just now\. /, "")}` : why}</p>
    </>
  );
}

/** `typing`: the person wants to answer this card in words instead of with its buttons. */
function Dock({ t, take, typing, type }: { t: Task; take: () => void; typing: boolean; type: (on: boolean) => void }) {
  const a = t.ask;
  const [open, setOpen] = useState(false);
  const words = (label: string) => <Type label={label} send={(x) => taskAnswer(t.card, "words", x)} take={take} />;
  let inside: ReactNode, below: ReactNode;
  if (t.state === "question" && a) {
    const several = a.picks.length > 1;
    inside = <><h2>{a.title}</h2>{a.note && <p className="p-note">{a.note}</p>}{!several && <p className="p-text">{a.why}</p>}<Picks card={a} n={t.card} arrow />{several && <p className="small">{a.why}</p>}</>;
    below = !a.picks.length ? words("Email address") : typing ? words("Name or email address") : <div className="dock-actions"><button className="btn" onClick={() => type(true)}>Someone else</button></div>;
  } else if (a?.mail && typing) {
    inside = <><h2>What should change?</h2><p className="p-text">For example “make it shorter” or “say Friday at eleven”.</p></>;
    below = <>{words("Your change")}<div className="dock-actions"><button className="btn" onClick={() => type(false)}>Back to the email</button></div></>;
  } else if (a?.mail) {
    inside = <><h2>{a.title}</h2>{a.note && <p className="p-note">{a.note}</p>}<Mail m={a.mail} why={a.why} /></>;
    below = <Answers card={a} n={t.card} change={() => type(true)} more={() => {}} open={false} />;
  } else if (a?.picks.length) {
    const [title, text] = a.holds[0] ?? ["", ""];
    inside = <><h2>{a.title}</h2>{!open && <p className="p-text">{a.why} In its own words:</p>}<div className="said"><b>{title}</b><span>{text.replaceAll("**", "")}</span></div>{!open && <p className="small">Not sent yet. Without your yes it is not sent.</p>}</>;
    below = <><Answers card={a} n={t.card} change={() => {}} more={() => setOpen(!open)} open={open} />{open && <><Picks card={a} n={t.card} /><p className="small">These only stop Google’s question. EsyPilot still waits for your click on Send, for every email.</p></>}</>;
  } else if (t.state === "question") {
    const [, first, rest] = /^(.+?[?.!])\s+(.+)$/s.exec(t.note) ?? [null, t.note, ""];
    inside = <><h2>{first}</h2>{rest && <p className="p-text">{rest}</p>}</>;
    below = words("Your answer");
  } else if (a) {
    inside = a.title && (
      <>
        <h2>{a.title}</h2>
        {a.holds.length ? <Holds holds={a.holds} why={a.why} /> : a.why && <p className="p-text">{a.why}</p>}
        {a.path && <p className="path">{a.path}</p>}
      </>
    );
    below = <Answers card={a} n={t.card} change={() => {}} more={() => {}} open={false} />;
  }
  return (
    <section className="dock" data-card tabIndex={-1} aria-label={a?.title || (t.state === "question" ? "Question" : "Paused")}>
      {inside && <div className="dock-text">{inside}</div>}
      {below}
    </section>
  );
}

/** Where the person has to go, and the words on the button. */
const HELP = { connect: ["email", "Connect Gmail"], sign_in: ["email", "Sign in again"], settings: ["email", "Open Settings"], gmail: ["gmail", "Open Gmail"] } as const;

/** Why a task ended, in EsyPilot's own words where it knows them. */
function Result({ t }: { t: Task }) {
  const buttons = (first: ReactNode, second?: ReactNode) => <div className="dock-actions">{first}{second}</div>;
  const go = (page: Parameters<typeof panelOpen>[0], label: string, main = true) => <button className={main ? "btn primary" : "btn"} onClick={() => panelOpen(page)}>{label}</button>;
  if (t.help) return <><p className="p-text">{t.note}</p>{buttons(go(HELP[t.help][0], HELP[t.help][1]))}</>;
  if (t.state === "cancelled") return <p className="p-text">No further step was started.{t.steps.some((s) => s.state === "done") && " The steps below are done and stay as they are."}</p>;
  if (t.state === "interrupted") {
    return <p className="p-text">{t.steps.some((s) => s.state === "unknown") ? "EsyPilot closed during the last step, so its result is unknown. Look in the app before you ask again." : "EsyPilot closed before this task was finished. No step was under way."}</p>;
  }
  switch (t.problem) {
    case "network": case "silent":
      return <p className="p-text">EsyPilot could not reach Google. Check the internet connection, then send your request again. It is still in the box.</p>;
    case "busy": case "limit":
      return <p className="p-text">{t.problem === "busy" ? "Google is busy just now." : "Your Google account has reached its usage limit for now."} Send your request again later. It is still in the box.</p>;
    case "no_credit":
      return <><p className="p-text">Your Gemini credits have run out. After you add credits, send your request again. New credits can take a little while to count.</p>{buttons(go("credits", "Add credits"), go("settings", "Open Settings", false))}</>;
    case "key":
      return <><p className="p-text">Google does not accept this key any more. Replace it in Settings, then send your request again.</p>{buttons(go("key", "Replace key"))}</>;
    case "account": case "model_unavailable":
      return <><p className="p-text">{t.note}</p>{buttons(go("key", "Open Settings"))}</>;
    default: {
      let lines = t.note.split("\n").filter(Boolean);
      // The engine's own line is last: the trail says it already, or it is what the person decided and comes first.
      if (t.unsure) lines = [...lines.slice(0, -1), "EsyPilot could not see that the last step worked, so check it in the app."];
      else if (saidNo(t)) lines = [`${lines.at(-1)}.`, ...lines.slice(0, -1)];
      return <>{lines.map((line, i) => <p key={i} className="p-text">{line}</p>)}</>;
    }
  }
}

const VOICE = [4, 4, 5, 7, 10, 14, 10, 16, 20, 14, 18, 12, 8, 11, 7, 5, 4, 4];

export function Panel({ state, task, read, said, mood, keys, onHide, take }: { state: AppState; task: Task | null; read: number; said: Said | null; mood: Mood; keys: number; onHide: () => void; take: () => void }) {
  const box = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [, tick] = useState(0);
  const [again, setAgain] = useState(false);
  const [typed, setTyped] = useState(0);
  const live = !!task && !ended(task);
  const listening = state.voice && (mood === "listening" || mood === "hearing");
  const card = task && waits(task) ? task.card : 0;
  const typing = !!card && typed === card;
  const [text, careful] = typing && !listening ? ["Needs an answer", true] : word(task, mood);
  const back = !!task && (again || (task.state === "failed" && !task.unsure && !saidNo(task)));

  useEffect(() => {
    if (!live) return;
    const every = setInterval(() => tick((n) => n + 1), 500);
    return () => clearInterval(every);
  }, [live]);
  useEffect(() => { if (live) setAgain(false); }, [task?.request]);
  useEffect(() => { if (!card) setTyped(0); }, [card]); // the next task counts its cards from 1 again

  // Where the keyboard goes: to the card and never to its buttons, else to the field, else to the panel. Only when the
  // person opened the panel, or when it already has the keyboard and something new came up.
  const focus = () => {
    const at = (what: string) => box.current?.querySelector<HTMLElement>(what);
    (at("[data-card] [data-field]") ?? at("[data-card]") ?? at("[data-field]") ?? box.current)?.focus();
  };
  useEffect(() => { if (keys) focus(); }, [keys]);
  useLayoutEffect(() => { if (live && body.current) body.current.scrollTop = body.current.scrollHeight; }, [task?.steps.length, card]);

  const field = live || listening ? "" : `${task?.request}${task?.state}${back}${said?.text}`;
  useEffect(() => { if (keys && document.hasFocus()) focus(); }, [card, typing, task?.state === "understanding", live, listening, field]);

  const send = (request: string) => taskStart(request, false);
  const marks = task ? trail(task) : [];
  const beginning = !!task && task.heard && live && !waits(task) && !task.steps.length && !task.stopping;
  return (
    <section className="panel" role="dialog" aria-label="EsyPilot" ref={box} tabIndex={-1}>
      <header className="p-head">
        <Face mood={faceOf(task, mood)} tone={state.settings.tone} size={36} />
        <div className="p-state">
          <div className="p-word">{careful && <span className="dot careful" aria-hidden="true" />}{text}</div>
          <div className="small num">{listening ? (mood === "listening" ? "Let go when you have finished" : "Turning your speech into text") : task ? under(task, live ? performance.now() - read : 0) : "Nothing running"}</div>
        </div>
        {live && !waits(task) && !beginning && !task.sending && <button className="p-round" aria-label="Pause" title="Pause" disabled={task.pausing || task.stopping} onClick={() => taskPause()}><Svg d="M9 6v12M15 6v12" /></button>}
        {live && !task.sending && <button className="btn" disabled={task.stopping} onClick={() => taskStop()}>Stop</button>}
        <button className="p-round" aria-label="Hide panel" title="Hide panel" onClick={onHide}><Svg d="M6 9l6 6 6-6" /></button>
      </header>
      <div className="p-body" ref={body}>
        {listening ? (
          <>
            {task?.state === "question" && <p className="p-text">{task.note}</p>}
            <div className={mood === "listening" ? "voice" : "voice quiet"} aria-hidden="true">{VOICE.map((d, i) => <span key={i} style={mood === "listening" ? { width: d, height: d } : undefined} />)}</div>
            <p className="small center">{mood === "listening" ? "The microphone is open only while you hold the keys." : "The microphone is closed. This happens on this PC."}</p>
          </>
        ) : task ? (
          <>
            {said && <p className="p-text" role="status">{said.problem}</p>}
            <h1 className="p-ask">{task.request}</h1>
            {beginning && <p className="small">Heard on this PC. The recording is not kept or sent.</p>}
            {ended(task) && task.told && <p className="p-text">{task.told}</p>}
            {ended(task) && <Result t={task} />}
            <Steps key={task.request + live} marks={marks} keep={live && task.state === "approval" && !typing && task.ask && (task.ask.mail || task.ask.picks.length) ? 0 : task.ask?.holds.length ? 2 : 4} />
          </>
        ) : (
          <>
            {said ? <p className="p-text" role="status">{said.problem}</p> : <p className="p-text">Say or type what you want done in your apps. Each step shows here, and EsyPilot asks before it sends, deletes or replaces something.</p>}
            {state.voice && <p className="small">Hold <span className="keys">{state.settings.shortcut.split("+").map((k) => <kbd key={k}>{k}</kbd>)}</span> to talk</p>}
          </>
        )}
      </div>
      {listening ? null
        : card ? <Dock key={card} t={task!} take={take} typing={typing} type={(on) => setTyped(on ? card : 0)} />
        : beginning ? <div className="p-foot"><button className="btn" onClick={() => { setAgain(true); taskStop(); }}>Stop and change the words</button></div>
        : task?.sending ? <div className="p-foot small">The email is with Google and can’t be stopped now.</div>
        : live ? <div className="p-foot small">You can also press <kbd>Esc</kbd> twice to stop.</div>
        : <Type key={field} label={task && !back ? "Type another task" : "Type a task"} start={said?.text || (back ? task!.request : "")} send={send} take={take}
            off={state.tasks === "key" ? "EsyPilot needs a Gemini key before it can do tasks." : state.tasks === "test" ? "Finish the AI setup before you send a task." : undefined} />}
    </section>
  );
}
