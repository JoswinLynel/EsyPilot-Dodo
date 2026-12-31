import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { providerPage, providerRemoveKey, providerSaveKey, providerSetModel, providerState, providerStop, providerTest, type Problem, type Provider } from "../shared/api";

const passing = (p: Problem | null | undefined) => p === "network" || p === "silent" || p === "busy";

/** The sidebar's few words. */
export function providerStatus(p: Provider | null): { text: string; careful: boolean } {
  if (!p?.saved) return { text: "Set up AI", careful: true };
  if (!p.ready) return { text: "Finish AI setup", careful: true };
  const problem = p.test?.problem;
  if (p.busy === "test" || !problem) return { text: "Gemini ready", careful: false };
  return { text: problem === "no_credit" ? "Gemini out of credits" : problem === "limit" ? "Gemini at its limit" : "Gemini not reachable", careful: true };
}

const number = (n: number) => n.toLocaleString("en-GB");
const day = (iso: string) => new Date(`${iso.slice(0, 10)}T12:00`);
const longDay = (iso: string) => {
  const d = day(iso);
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
};
const testedAt = (at: string) => `${day(at).toDateString() === new Date().toDateString() ? "today" : longDay(at)} at ${at.slice(11)}`;

function state(p: Provider): { text: string; dot: "" | "careful" | "off" } {
  const problem = p.test?.problem;
  if (p.busy === "check") return { text: "Checking the key with Google. This uses no credits", dot: "off" };
  if (p.busy === "test") return { text: "Testing the connection", dot: "off" };
  if (!p.saved) return p.refused ? { text: "No key saved", dot: "careful" } : { text: "No key yet", dot: "off" };
  if (p.ready) {
    if (!problem) return { text: `In use. Key saved ${longDay(p.saved)}, tested ${p.test ? testedAt(p.test.at) : "earlier"}`, dot: "" };
    return { text: `In use, but ${problem === "no_credit" ? "out of credits" : problem === "limit" ? "at its usage limit" : "not reachable"}`, dot: "careful" };
  }
  const text = !p.test ? "Key saved. Test it once to finish"
    : !problem ? "Key saved. This model cannot do tasks"
    : problem === "no_credit" ? "Key saved, but out of credits"
    : problem === "key" ? "Key saved, but Google does not accept it"
    : problem === "account" ? "Key saved, but Google refuses its project"
    : passing(problem) ? "Key saved, but Google is not reachable"
    : "Key saved. The test did not finish";
  return { text, dot: "careful" };
}

export function ProviderCard({ p, set }: { p: Provider; set: (p: Provider) => void }) {
  const [open, setOpen] = useState<"" | "form" | "remove">("");
  const [typed, setTyped] = useState(false);
  const [error, setError] = useState("");
  const input = useRef<HTMLInputElement>(null);
  // Buttons come and go with each step, so the keyboard focus is sent to where the next one is.
  const [focus, setFocus] = useState("");
  useEffect(() => {
    const next = focus && document.getElementById(focus);
    if (!next) return; // not drawn yet: the next render tries again
    next.focus();
    setFocus("");
  });

  const run = (work: Promise<Provider>, then: (p: Provider) => void) => {
    setError("");
    work.then((next) => { set(next); then(next); }, (e) => {
      setError(String(e));
      providerState().then(set);
    });
  };
  const page = (which: "keys" | "billing") => { setError(""); providerPage(which).catch((e) => setError(String(e))); };
  const studio = (words: string) => <button type="button" className="link" onClick={() => page("keys")}>{words}</button>;
  const show = (what: "" | "form" | "remove", to: string) => { setOpen(what); setTyped(false); setError(""); setFocus(to); };

  const save = (e: FormEvent) => {
    e.preventDefault();
    const key = input.current?.value ?? "";
    if (!key.trim() || p.busy) return;
    input.current!.value = ""; // the window keeps nothing of it
    setTyped(false);
    setFocus("ai-stop");
    run(providerSaveKey(key), (next) => {
      if (next.refused || !next.saved || next.busy) { setFocus("ai-key"); return; }
      setOpen("");
      setFocus("ai-test");
    });
  };
  const test = () => {
    setFocus("ai-stop");
    run(providerTest(), () => setFocus("ai-test"));
  };
  const remove = () => run(providerRemoveKey(), () => show("", "ai-add"));

  const checking = p.busy === "check", testing = p.busy === "test";
  const form = open === "form" || checking;
  const { text, dot } = state(p);
  const problem = testing ? null : p.test?.problem ?? null;
  const settled = p.ready && !problem;
  const tested = !testing && p.test && !p.test.tool;
  // The last test's steps; before any test only the key has been checked.
  const reached = [p.test?.key ?? true, p.test?.answers ?? false, p.test?.tool ?? false];
  const failedAt = tested ? reached.indexOf(false) : -1;
  const failed = [problem === "key" ? "Not accepted" : problem === "account" ? "Refused" : "Not reached", problem === "no_credit" ? "No credits" : problem === "account" ? "Refused" : "No answer", problem ? "No second answer" : "Did not use the tool"];
  const models = [...p.models].sort((a, b) => Number(b.id === p.recommended) - Number(a.id === p.recommended));

  return (
    <section className="card ai" aria-labelledby="ai">
      <div className="card-head"><h2 id="ai" className="card-title" tabIndex={-1}>AI provider</h2></div>
      <p className="small ai-note">
        {!p.saved && "EsyPilot needs an AI provider to understand what you ask. Add a key from one you have an account with. "}
        {p.saved ? "EsyPilot" : "It"} uses one at a time and never switches by itself.
      </p>

      <div className="provider" role="group" aria-label="Google Gemini">
        <div className="provider-head">
          <div className="row-text">
            <span className="provider-name">Google Gemini</span>
            <span className="provider-state" role="status"><span className={`dot ${dot}`} aria-hidden="true" />{text}</span>
          </div>
          {!p.saved && !form && <button id="ai-add" className="btn primary" onClick={() => show("form", "ai-key")}>Add key</button>}
          {p.saved && !form && !p.busy && open !== "remove" && (
            <div className="end">
              {p.ready && !passing(problem) && <button id="ai-test" className="btn" onClick={test}>Test again</button>}
              <button id="ai-replace" className="btn" onClick={() => show("form", "ai-key")}>Replace key</button>
              <button id="ai-remove" className="btn" onClick={() => show("remove", "ai-keep")}>Remove key</button>
            </div>
          )}
        </div>

        {error && <Warn>{error}</Warn>}

        {open === "remove" && !p.busy && (
          <Warn actions={<><button id="ai-keep" className="btn" onClick={() => show("", "ai-remove")}>Cancel</button><button className="btn" onClick={remove}>Remove key</button></>}>
            <strong>Remove the Gemini key?</strong><br />
            EsyPilot deletes it from this PC and tasks stop until you add another. The key itself keeps working until you delete it in {studio("Google AI Studio")}.
          </Warn>
        )}

        {form && (
          <>
            {p.refused && !checking && <Warn><Refused problem={p.refused} studio={studio} />{p.saved && " The key you had is still saved."}</Warn>}
            <form onSubmit={save} onKeyDown={(e) => { if (e.key === "Escape" && !checking) show("", p.saved ? "ai-replace" : "ai-add"); }}>
              <label className="label" htmlFor="ai-key">Gemini API key</label>
              <div className="key-line">
                <input id="ai-key" ref={input} className="key-input" type="password" autoComplete="off" spellCheck={false} disabled={checking}
                  placeholder={checking ? "Checking with Google" : "Paste your key"} onChange={(e) => { setTyped(e.target.value.trim() !== ""); setError(""); }} />
                <div className="end">
                  {checking ? <button key="stop" id="ai-stop" type="button" className="btn" onClick={() => providerStop()}>Cancel</button> : (
                    <>
                      <button key="cancel" type="button" className="btn" onClick={() => show("", p.saved ? "ai-replace" : "ai-add")}>Cancel</button>
                      <button type="submit" className="btn primary" disabled={!typed}>Check and save</button>
                    </>
                  )}
                </div>
              </div>
            </form>
            <dl className="facts">
              <dt>Where it is kept</dt><dd>In Windows Credential Manager, for your Windows user on this PC. You see dots while you paste, and nothing of it afterwards.</dd>
              <dt>Where it is sent</dt><dd>Only to Google, to use Gemini.</dd>
              <dt>What Google will see</dt><dd>What you ask, and the text of the app EsyPilot is working in. With paid credits Google does not use it to improve its products. On the free tier it does.</dd>
              <dt>No key yet?</dt><dd>{studio("Create one in Google AI Studio")}</dd>
            </dl>
          </>
        )}

        {p.saved && !form && open !== "remove" && (
          <>
            {problem && (
              <Warn actions={problem === "no_credit" ? <button className="btn" onClick={() => page("billing")}>Add credits</button>
                : p.ready && passing(problem) && <button id="ai-test" className="btn" onClick={test}>Try again</button>}>
                <Failed problem={problem} studio={studio} />
              </Warn>
            )}
            <div>
              <label className="label" htmlFor="ai-model">Model</label>
              <div className="key-line">
                <select id="ai-model" className="model" value={p.model ?? ""} disabled={!!p.busy} onChange={(e) => run(providerSetModel(e.target.value), () => {})}>
                  {!models.some((m) => m.id === p.model) && <option value={p.model ?? ""}>{p.model}</option>}
                  {models.map((m) => <option key={m.id} value={m.id}>{m.name}{m.id === p.recommended ? " (recommended)" : ""}</option>)}
                </select>
                {testing ? <button id="ai-stop" className="btn" onClick={() => providerStop()}>Stop</button>
                  : !p.ready && <button id="ai-test" className="btn primary" disabled={!!p.busy} onClick={test}>Test connection</button>}
              </div>
            </div>
            <ul className="trail" aria-label="Connection test">
              {["Key accepted", "Model answers", "Uses a tool"].map((label, i) => {
                const how = i === failedAt ? "no" : reached[i] ? "" : "wait";
                return <li key={label} className={how}>{how === "no" ? failed[i] : label}<span className="sr-only">{how === "no" ? ", failed" : how ? ", not yet" : ", done"}</span></li>;
              })}
            </ul>
            {tested && !problem && <Warn>This model answers but did not use the test tool, which EsyPilot needs to work in your apps. Choose another model and test again.</Warn>}
            {!settled && !tested && <p className="small">The test sends two short requests, paid from your credits. They contain nothing of yours.</p>}
            {(p.ready || p.sent > 0 || p.uncounted > 0) && (
              <dl className="facts">
                <dt>EsyPilot’s use in {new Date().toLocaleDateString("en-GB", { month: "long" })}</dt>
                <dd className="num">
                  {number(p.sent)} tokens sent{p.cached > 0 && ` (${number(p.cached)} of them reused at a lower price)`}, {number(p.received)} received
                  {p.uncounted > 0 && <><br />Not included: {p.uncounted === 1 ? "1 reply that ended before Google counted it. It" : `${number(p.uncounted)} replies that ended before Google counted them. They`} may still be charged.</>}
                </dd>
                <dt>Cost and credits</dt><dd><button type="button" className="link" onClick={() => page("billing")}>See them in Google AI Studio</button></dd>
              </dl>
            )}
          </>
        )}
      </div>

      <div className="provider" role="group" aria-label="OpenAI">
        <div className="provider-head">
          <div className="row-text">
            <span className="provider-name">OpenAI</span>
            <span className="provider-state"><span className="dot off" aria-hidden="true" />Not available in EsyPilot yet</span>
          </div>
        </div>
      </div>
    </section>
  );
}

export function Warn({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="warn" role="alert">
      <svg className="icon" aria-hidden="true"><use href="#i-alert" /></svg>
      <p>{children}</p>
      {actions && <div className="end">{actions}</div>}
    </div>
  );
}

type Studio = (words: string) => ReactNode;

/** Why a pasted key was not saved. */
function Refused({ problem, studio }: { problem: Problem; studio: Studio }) {
  if (problem === "key") return <>Google did not accept this key, so it was not saved. If you made it just now, wait a minute and paste it again. If it is an older key, check in {studio("Google AI Studio")} that it is restricted to the Gemini API.</>;
  if (problem === "account") return <>Google refused this key or its project, so it was not saved. Check the key, its project and its billing in {studio("Google AI Studio")}.</>;
  if (problem === "network") return <>EsyPilot could not reach Google, so the key was not saved. Check the internet connection and paste it again.</>;
  if (problem === "model_unavailable") return <>Google offers this key no model that can do tasks, so it was not saved. Check its project in {studio("Google AI Studio")}.</>;
  return <>Google could not check this key just now, so it was not saved. Paste it again in a moment.</>;
}

/** Why the connection test stopped. */
function Failed({ problem, studio }: { problem: Problem; studio: Studio }) {
  switch (problem) {
    case "network": return <>EsyPilot could not reach Google. Your key is still saved. Check the internet connection.</>;
    case "busy":
    case "silent": return <>Google is busy or did not answer in time. Your key is still saved. Try again in a moment.</>;
    case "no_credit": return <><strong>Your Gemini credits have run out</strong><br />Tasks wait until you add credits. New credits can take a little while to count.</>;
    case "limit": return <>This key has reached its usage limit with Google for now. Try again later, or see the limit in {studio("Google AI Studio")}.</>;
    case "key": return <>Google does not accept this key any more. Replace it, or check it in {studio("Google AI Studio")}.</>;
    case "account": return <>Google refuses this key’s project. Check its billing and verification in {studio("Google AI Studio")}.</>;
    case "model_unavailable": return <>This model is not available to your account. Choose another model and test again.</>;
    default: return <>Google did not complete the test with this model. Test again, or choose another model.</>;
  }
}
