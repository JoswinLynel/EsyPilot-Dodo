import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { gmailCheck, gmailConnect, gmailDisconnect, gmailName, gmailPage, gmailState, gmailStop, type Gmail } from "../shared/api";
import { Warn } from "./provider";

const CAN = ["What EsyPilot can do", "Write and send its own emails, and look up people saved in your contacts."];
const CANT = ["What it can’t do", "Read your inbox, your sent emails or your drafts. Google gives it no access to them."];
const TO_GEMINI = ["Goes to Gemini", "What you ask, the subject and text of the email, and the names of the people and files in it."];
const TO_GMAIL = ["Goes to Gmail", "The finished email, with the addresses, the files and the name under it."];
const NOT_GEMINI = ["Never goes to Gemini", "Email addresses from your contacts, and what is inside a file."];
const NEXT = ["What happens next", "Your browser opens Google’s page. You sign in there, so EsyPilot never sees your password, and you tick what it may do."];
const KEPT = ["Where they are kept", "In Windows Credential Manager, for your Windows user on this PC."];

const Facts = ({ all }: { all: ReactNode[][] }) => (
  <dl className="facts">{all.map(([what, text], i) => <div key={i} className="fact"><dt>{what}</dt><dd>{text}</dd></div>)}</dl>
);

export function GmailCard({ g, set }: { g: Gmail; set: (g: Gmail) => void }) {
  const [open, setOpen] = useState<"" | "form" | "leave">("");
  const [typed, setTyped] = useState(false);
  const [error, setError] = useState("");
  const [name, setName] = useState(g.name);
  const id = useRef<HTMLInputElement>(null);
  const secret = useRef<HTMLInputElement>(null);
  // Buttons come and go with each step, so the keyboard focus is sent to where the next one is.
  const [focus, setFocus] = useState("");
  useEffect(() => {
    const next = focus && document.getElementById(focus);
    if (!next) return; // not drawn yet: the next render tries again
    next.focus();
    setFocus("");
  });
  // Google is asked only when the person looks at this card.
  useEffect(() => { if (g.signed) gmailCheck().then(set); }, []);

  const run = (work: Promise<Gmail>, then: (g: Gmail) => void) => {
    setError("");
    work.then((next) => { set(next); then(next); }, (e) => {
      setError(String(e));
      setFocus("gm-id"); // only drawn while the form is open
      gmailState().then(set);
    });
  };
  const show = (what: "" | "form" | "leave", to: string) => { setOpen(what); setTyped(false); setError(""); setFocus(to); };
  const page = (which: "setup" | "clients" | "connections" | "signin") => { setError(""); gmailPage(which).catch((e) => setError(String(e))); };
  const link = (words: string, which: Parameters<typeof page>[0]) => <button type="button" className="link" onClick={() => page(which)}>{words}</button>;

  const signIn = (codes?: [string, string]) => {
    setFocus("gm-stop");
    run(gmailConnect(...(codes ?? [])), (next) => {
      if (next.problem === "codes") { show("form", "gm-id"); return; }
      setOpen("");
      setFocus(next.signed && !next.ended ? "gm-leave" : "gm-connect");
    });
  };
  const connect = () => (g.codes ? signIn() : show("form", "gm-id"));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const codes: [string, string] = [id.current?.value.trim() ?? "", secret.current?.value.trim() ?? ""];
    if (!codes[0] || !codes[1] || g.busy) return;
    id.current!.value = secret.current!.value = ""; // the window keeps nothing of them
    setTyped(false);
    signIn(codes);
  };
  const changed = () => { setTyped(!!id.current?.value.trim() && !!secret.current?.value.trim()); setError(""); };
  const leave = () => run(gmailDisconnect(), () => show("", "gm-connect"));
  const saveName = (e: FormEvent) => {
    e.preventDefault();
    run(gmailName(name), (next) => setName(next.name));
  };

  const problem = g.busy ? null : g.problem;
  const unticked = problem === "no_permission";
  const connected = g.signed && !g.ended && !unticked;
  const form = open === "form" && !g.busy;
  const leaving = open === "leave" && !g.busy;
  const as = (words: string, otherwise: string) => (g.address ? `${words} as ${g.address}` : otherwise);
  const [text, dot] = g.busy === "browser" ? ["Waiting for you in your browser", "off"]
    : g.busy === "finish" ? ["Checking the connection with Google", "off"]
    : g.busy === "leave" ? ["Disconnecting", "off"]
    : connected ? [as("Connected", "Connected"), problem ? "careful" : ""]
    : g.signed ? [as("Was connected", "Not connected"), "careful"]
    : ["Not connected", problem || g.left ? "careful" : "off"];
  const buttons = !g.busy && !form && !leaving;

  return (
    <section className="card ai" aria-labelledby="email">
      <div className="card-head"><h2 id="email" className="card-title" tabIndex={-1}>Email</h2></div>
      <p className="small ai-note">EsyPilot writes emails for your Gmail account and sends one only after you click Send.</p>
      <div className="provider" role="group" aria-label="Gmail">
        <div className="provider-head">
          <div className="row-text">
            <span className="provider-name">Gmail</span>
            <span className="provider-state" role="status"><span className={`dot ${dot}`} aria-hidden="true" />{text}</span>
          </div>
          {buttons && (
            <div className="end">
              {!connected && <button id="gm-connect" className="btn primary" onClick={connect}>{g.signed || unticked ? "Sign in again" : "Connect Gmail"}</button>}
              {connected && !g.contacts && <button id="gm-connect" className="btn" onClick={connect}>Allow contacts</button>}
              {g.signed && <button id="gm-leave" className="btn" onClick={() => show("leave", "gm-keep")}>Disconnect</button>}
            </div>
          )}
        </div>

        {error && <Warn>{error}</Warn>}

        {g.busy === "browser" && (
          <>
            <div className="key-line">
              <button id="gm-stop" className="btn" onClick={() => gmailStop()}>Stop</button>
              <span className="small">Sign in on Google’s page and tick what EsyPilot may do. It waits five minutes.</span>
            </div>
            <Facts all={[["Page not there?", link("Open it again", "signin")]]} />
          </>
        )}

        {leaving && (
          <Warn actions={<><button id="gm-keep" className="btn" onClick={() => show("", "gm-leave")}>Cancel</button><button className="btn" onClick={leave}>Disconnect</button></>}>
            <strong>Disconnect Gmail?</strong><br />
            EsyPilot asks Google to cancel its access and deletes the sign-in from this PC. Your emails and drafts stay in Gmail. The two codes stay on this PC for next time.
          </Warn>
        )}

        {!g.busy && !leaving && (g.left
          ? <Warn actions={<button className="btn" onClick={() => page("connections")}>Open Google’s page</button>}>The sign-in is deleted from this PC, but EsyPilot could not reach Google to cancel its access there. You can cancel it yourself.</Warn>
          : problem === "codes" ? <Warn>Google did not accept the two codes. Check that both are complete and belong together, then paste them again.</Warn>
          : g.signed && g.ended ? <Warn>Google no longer accepts this sign-in. This happens after six months without use, or when you change your password. Your drafts are still in Gmail.</Warn>
          : problem === "declined" && connected ? <Warn>You did not allow it on Google’s page, so nothing has changed.</Warn>
          : problem === "not_switched_on" || problem === "not_agent" ? (
            <Warn actions={<><button className="btn" onClick={() => page("clients")}>Open Google’s page</button><button className="btn" onClick={() => run(gmailCheck(), () => {})}>Try again</button></>}>{g.said}</Warn>
          ) : problem && <Warn>{g.said}</Warn>)}

        {form && (
          <>
            <form onSubmit={submit} onKeyDown={(e) => { if (e.key === "Escape") show("", "gm-connect"); }}>
              <div className="pair">
                <div><label className="label" htmlFor="gm-id">Client ID</label><input id="gm-id" ref={id} className="key-input" type="text" autoComplete="off" spellCheck={false} placeholder="Ends in .apps.googleusercontent.com" onChange={changed} /></div>
                <div><label className="label" htmlFor="gm-secret">Client secret</label><input id="gm-secret" ref={secret} className="key-input" type="password" autoComplete="off" spellCheck={false} placeholder="Paste the secret" onChange={changed} /></div>
              </div>
              <div className="form-end">
                <button type="button" className="btn" onClick={() => show("", "gm-connect")}>Cancel</button>
                <button type="submit" className="btn primary" disabled={!typed}>Continue in your browser</button>
              </div>
            </form>
            <Facts all={[NEXT, KEPT, TO_GEMINI, TO_GMAIL, NOT_GEMINI, ["No codes yet?", link("Create them on Google’s page", "setup")]]} />
          </>
        )}

        {!g.busy && !form && !leaving && (connected || unticked) && (
          <ul className="trail" aria-label="Connection">
            {[["Signed in", ""], unticked ? ["Emails not allowed", "no"] : ["Emails allowed", ""], unticked ? ["Contacts", "wait"] : g.contacts ? ["Contacts allowed", ""] : ["Contacts not allowed", "wait"]].map(([label, how]) => (
              <li key={label} className={how}>{label}<span className="sr-only">{how ? ", missing" : ", done"}</span></li>
            ))}
          </ul>
        )}

        {connected && !g.busy && !leaving && (
          <>
            {!g.contacts && <p className="small">EsyPilot can’t look anyone up, so it writes only to addresses you type yourself.</p>}
            <form onSubmit={saveName}>
              <label className="label" htmlFor="gm-name">Name under your emails</label>
              <div className="key-line">
                <input id="gm-name" className="key-input short" type="text" maxLength={100} autoComplete="off" value={name} onChange={(e) => setName(e.target.value)} />
                <button type="submit" className="btn" disabled={name.trim() === g.name}>Save</button>
              </div>
              <p className="small field-note">Goes at the end of each email. Leave it empty for none.</p>
            </form>
            <Facts all={[CAN, CANT, TO_GEMINI, TO_GMAIL, NOT_GEMINI]} />
          </>
        )}

        {buttons && !g.signed && !unticked && !g.left && <Facts all={[CAN, CANT]} />}
        {buttons && !connected && g.codes && <Facts all={[["The two codes", <>Saved on this PC. <button type="button" className="link" onClick={() => show("form", "gm-id")}>Use other codes</button></>]]} />}
      </div>
    </section>
  );
}
