// Writes and sends emails in the real app by keyboard alone, through every state drawn for it (Milestone 5 plan, step 5),
// with stand-ins on this PC for both Gemini and Google, and takes a picture of each state. All people, keys and codes are
// invented, no real email is written and no browser is opened: this checks EsyPilot's side and says nothing about them.
//   node scripts/email-check.mjs <EsyPilot.exe> <empty output folder>
import { createServer } from "node:http";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const [exe, outArg] = process.argv.slice(2);
if (!exe || !outArg) { console.error("usage: node email-check.mjs <EsyPilot.exe> <empty output folder>"); process.exit(2); }
const out = resolve(outArg), data = join(out, "data"), files = join(out, "files");
if (existsSync(out) && readdirSync(out).length) { console.error(`${out} is not empty`); process.exit(2); }
mkdirSync(data, { recursive: true });
mkdirSync(files);
writeFileSync(join(files, "Quote spring order.pdf"), Buffer.alloc(1_200_000, "x"));

const results = [], pictures = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail: String(detail) }); console.log(`${ok ? "pass" : "FAIL"}  ${name}${!ok && detail !== "" ? `  (${detail})` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- the stand-in for Google's sign-in, contacts and Gmail
const ID = "123-invented.apps.googleusercontent.com", SECRET = "INVENTED-secret", ME = "sam.reed@example.com";
const SCOPES = ["openid", "email", ...["gmail.send", "gmail.drafts.create", "contacts.readonly"].map((s) => `https://www.googleapis.com/auth/${s}`)];
const WORST = "Maximiliana-Alexandrina von Hohenstaufen-Wolkenkuckucksheim (Procurement and Facilities)";
const contacts = [["Cecilia Moss", "cecilia.moss@example.com"], ["Cecilia Moss", "cecilia@mossandhart.example"], ["Cecilia Hart", "c.hart@example.com"], ["Ben Archer", "ben.archer@example.com"],
  ...Array.from({ length: 12 }, (_, i) => [`${WORST} ${i}`, `maximiliana-alexandrina.von.hohenstaufen-wolkenkuckucksheim.${i}@a-remarkably-long-company-name.example`])].map(([name, email]) => ({ name, email }));
let pass = null, token = "", n = 0, wait = 0, fault = "", open = null;
const opened = [], asked = new Map(), mails = [], drafts = [], answers = [];
const google = async (req, res, url, body) => {
  const json = (status, v) => { res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(v)); };
  if (url.pathname === "/opened") {
    const page = new URL(url.searchParams.get("u"));
    opened.push(page.href);
    res.end();
    if (!page.pathname.endsWith("/auth")) return;
    const to = new URL(page.searchParams.get("redirect_uri")), code = `code${++n}`;
    asked.set(code, page.searchParams.get("code_challenge"));
    to.searchParams.set("state", page.searchParams.get("state"));
    to.searchParams.set("code", code);
    return fetch(to).then((r) => r.text(), () => {});
  }
  if (url.pathname === "/token") {
    const f = new URLSearchParams(body), signIn = f.get("grant_type") === "authorization_code";
    if (signIn ? asked.get(f.get("code")) !== createHash("sha256").update(f.get("code_verifier")).digest("base64url") : f.get("refresh_token") !== pass) return json(400, { error: "invalid_grant" });
    if (signIn) pass = `pass${++n}`;
    token = `token${++n}`;
    const note = Buffer.from(JSON.stringify({ aud: ID, email: ME })).toString("base64url");
    return json(200, { access_token: token, expires_in: 3600, scope: SCOPES.join(" "), id_token: `e30.${note}.c2ln`, ...(signIn && { refresh_token: pass }) });
  }
  if (req.headers.authorization !== `Bearer ${token}`) return json(401, { jsonrpc: "2.0", id: 1, result: { isError: true, content: [{ type: "text", text: "Request had invalid authentication credentials." }], _meta: { "google.com/error": { code: 401 } } } });
  const { name, arguments: a, inputResponses, requestState } = JSON.parse(body).params;
  const done = (v) => json(200, { jsonrpc: "2.0", id: 1, result: { resultType: "complete", content: [], structuredContent: v } });
  if (name === "search_contacts") {
    const found = contacts.filter((c) => a.query.toLowerCase().split(" ").every((q) => c.name.toLowerCase().split(/[ -]/).some((w) => w.startsWith(q))));
    return done(found.length ? { results: found } : {});
  }
  await sleep(wait);
  if (name === "create_draft") { drafts.push(a); return done({ id: "r1" }); }
  const answer = inputResponses?.approval_choice?.content?.approval_choice;
  if (!answer || requestState !== open) {
    open = `note${++n}`;
    const choice = { type: "string", title: "Allow EsyPilot to use send_message for these recipients?", enum: ["ALLOW_ONCE", "ALLOW_AUDIENCE_ALWAYS", "ALLOW_TOOL_ALWAYS", "DENY_ONCE"], enumNames: ["Allow once", "Always allow for these recipients", "Always allow this tool", "Don’t allow"] };
    const params = { mode: "form", message: `**${a.subject}**\nTo: ${a.to.join(", ")}`, requestedSchema: { type: "object", required: ["approval_choice"], properties: { approval_choice: choice } } };
    return json(200, { jsonrpc: "2.0", id: 1, result: { resultType: "input_required", inputRequests: { approval_choice: { method: "elicitation/create", params } }, requestState: open } });
  }
  open = null;
  answers.push(answer);
  if (answer === "DENY_ONCE") return json(200, { jsonrpc: "2.0", id: 1, result: { isError: true, resultType: "complete", content: [{ type: "text", text: "Action canceled. The user declined the confirmation request." }] } });
  const f = fault;
  fault = "";
  if (f === "refused") return json(200, { jsonrpc: "2.0", id: 1, result: { isError: true, resultType: "complete", content: [{ type: "text", text: "no" }], _meta: { "google.com/error": { code: 429, details: [{ reason: "RATE_LIMIT_EXCEEDED" }] } } } });
  mails.push(a);
  if (f === "lost") return req.socket.destroy();
  done({ id: "m1" });
};

// ---- the stand-in for Gemini: what it does for each request, one list of calls for each reply
const HI = (when) => `Hi Cecilia,\n\nthe meeting moves to Friday at ${when}.\n\nBest wishes`;
const write = (to, subject, text, more = {}) => ["write_email", { to, subject, text, ...more }];
const send = ["send_email", {}], end = () => [["finish", { summary: "I did it.", done: true }]];
const plan = ["update_plan", { steps: ["Find the person", "Send the email"] }];
const MEETING = "Tell Cecilia the meeting moves to Friday at ten", QUOTE = "Send Cecilia Hart the quote and copy Ben in";
const LONG = `Hi Cecilia,\n\nthe quote for the spring order is attached. The prices hold until the end of January.\n\nTwo things changed since we spoke. The delivery now comes in two parts, because the large frames need three more weeks. And the invoice goes to your office in Leeds, as you asked.\n\nCould we go through it on Friday at ten? If that does not suit you, tell me a time that does.\n\nBest wishes`;
const scripts = {
  [MEETING]: [() => [plan, write(["Cecilia"], "Meeting on Friday", HI("ten")), send], (t) => t.includes("the person said") ? [write(["Cecilia"], "Meeting on Friday", HI("eleven")), send] : end()],
  "Tell Arch the meeting moves to Friday": [() => [write(["Arch"], "Meeting on Friday", HI("ten")), send], end],
  "Tell Marta the meeting moves to Friday": [() => [write(["Marta"], "Meeting on Friday", HI("ten")), send], end],
  [QUOTE]: [() => [["find_files", { folder: files, words: "quote", kind: null }]], (t) => [write(["Cecilia Hart"], "Spring order, meeting on Friday", LONG, { cc: ["Ben"], files: [t.match(/\bf\d+\b/)?.[0] ?? "none"] }), send], end],
  "Tell Ben the meeting moves to Friday": [() => [write(["Ben"], "Meeting on Friday", HI("ten")), send], end],
  "Tell Maximiliana about the frames": [() => [write(["Maximiliana"], "Averyveryverylongsubjectwithoutasinglespace".repeat(5), "Averyveryverylongwordwithoutasinglespace".repeat(30)), send], end],
};
const sent = [];
const sse = (events) => events.map((e) => `data: ${JSON.stringify(e)}\n\n`).join("") + "data: [DONE]\n\n";
const step = (index, s, delta) => [{ event_type: "step.start", index, step: s }, { event_type: "step.delta", index, delta }, { event_type: "step.stop", index }];
const usage = { total_input_tokens: 210, total_output_tokens: 12, total_thought_tokens: 30, total_cached_tokens: 0 };
const gemini = async (req, res, url, body) => {
  if (url.pathname.startsWith("/v1beta/models")) { res.writeHead(200, { "content-type": "application/json" }); return res.end(JSON.stringify({ models: [{ name: "models/gemini-3.8-flash", displayName: "Gemini 3.8 Flash", supportedGenerationMethods: ["generateContent"] }] })); }
  const { input, tools } = JSON.parse(body), results = input.filter((s) => s.type === "function_result"), task = Object.keys(scripts).find((r) => body.includes(JSON.stringify(r).slice(1, -1)));
  res.writeHead(200, { "content-type": "text/event-stream" });
  const calls = (list) => res.end(sse([...step(0, { type: "thought" }, { type: "thought_signature", signature: "sig" }),
    ...list.flatMap(([name, args], i) => step(i + 1, { type: "function_call", id: `t${n++}`, name, arguments: {} }, { type: "arguments_delta", arguments: JSON.stringify(args) })), { event_type: "interaction.completed", interaction: { status: "requires_action", usage } }]));
  if (!task) { // the test in Settings
    if (!results.length) return calls([["look_up", { entry: "garden" }]]);
    return res.end(sse([...step(0, { type: "model_output" }, { type: "text", text: results[0].result[0].text }), { event_type: "interaction.completed", interaction: { status: "completed", usage } }]));
  }
  sent.push({ body, tools: tools.length });
  const turn = input.filter((s) => s.type === "thought").length, last = results.map((s) => s.result[0].text);
  if (tools.length === 21) return calls([["write_email", {}]]); // Gmail is not connected
  calls((scripts[task][turn] ?? end)(last.slice(turn === 1 && task === MEETING ? -1 : 0).join("\n")));
};
const serve = async (f) => {
  const s = createServer((req, res) => { let body = ""; req.on("data", (d) => (body += d)); req.on("end", () => f(req, res, new URL(req.url, "http://x"), body)); });
  await new Promise((r) => s.listen(0, "127.0.0.1", r));
  return [s, `http://127.0.0.1:${s.address().port}`];
};
const [g, googleAt] = await serve(google), [m, geminiAt] = await serve(gemini);

// ---- the app
const port = 9300 + (process.pid % 600);
const start = () => spawn(exe, ["--minimized"], { env: { ...process.env, ESYPILOT_DATA_DIR: data, ESYPILOT_TEST_GOOGLE: googleAt, ESYPILOT_TEST_PROVIDER: geminiAt, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
async function attach(page) {
  for (let i = 0; i < 100; i++) {
    const list = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
    const t = list.find((t) => t.type === "page" && /tauri\.localhost/.test(t.url) && /dodo\.html/.test(t.url) === (page === "dodo"));
    if (t) {
      const ws = new WebSocket(t.webSocketDebuggerUrl), waiting = new Map();
      await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
      let k = 0;
      ws.onmessage = (e) => { const v = JSON.parse(e.data); if (v.id) { waiting.get(v.id)?.(v); waiting.delete(v.id); } };
      const send = (method, params = {}) => new Promise((r) => { waiting.set(++k, r); ws.send(JSON.stringify({ id: k, method, params })); });
      const js = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails)); return r.result.result.value; };
      return { send, js };
    }
    await sleep(200);
  }
  throw new Error(`no ${page} window`);
}
// Started once to make its database, so that the run itself says nothing aloud, and may look into the test folder.
let app = start(), w;
for (let i = 0; i < 100 && !existsSync(join(data, "esypilot.db")); i++) await sleep(100);
await sleep(2000);
app.kill();
await sleep(1000);
const db = (f) => { const d = new DatabaseSync(join(data, "esypilot.db")); try { return f(d); } finally { d.close(); } };
db((d) => {
  d.prepare("INSERT INTO settings (key, value) VALUES ('speak', 'false') ON CONFLICT(key) DO UPDATE SET value = 'false'").run();
  d.prepare("INSERT INTO folder_grants (path, can_change, granted_ms, provider) VALUES (?, 0, ?, 'gemini')").run(files, Date.now());
});
app = start();

const text = () => w.js("document.querySelector('.panel, .main')?.innerText ?? ''");
const until = async (what, ms = 10000) => { const end = Date.now() + ms; let t; do { t = await text(); if (t.includes(what)) return true; await sleep(40); } while (Date.now() < end); console.log(`waited for "${what}", saw:\n${t}`); return false; };
const codes = { Tab: 9, Enter: 13, Escape: 27, Space: 32, End: 35 };
const press = async (key, ms = 80) => {
  const k = { key: key === "Space" ? " " : key, code: key, windowsVirtualKeyCode: codes[key] };
  await w.send("Input.dispatchKeyEvent", { type: "keyDown", ...k, ...(key === "Enter" ? { text: "\r" } : key === "Space" ? { text: " " } : {}) });
  await w.send("Input.dispatchKeyEvent", { type: "keyUp", ...k });
  await sleep(ms);
};
const at = () => w.js("(() => { const e = document.activeElement; return e.matches('.dock') ? 'the card' : e.matches('.panel') ? 'the panel' : e.getAttribute('aria-label') || e.innerText || e.tagName; })()");
const tabTo = async (what) => { for (let i = 0; i < 24; i++) { if ((await at()).trim().split("\n")[0] === what) return true; await press("Tab"); } return false; };
const push = async (button, ms = 200) => { await sleep(520); const there = await tabTo(button); check(`keyboard reaches "${button}"`, there, await at()); await press("Enter", ms); };
const type = async (words) => { await w.js("document.activeElement.select?.()"); await w.send("Input.insertText", { text: words }); await press("Enter"); };
const said = async (name, ...all) => { const t = await text(); const miss = all.filter((a) => !t.includes(a)); check(name, !miss.length, `missing ${JSON.stringify(miss)} in ${JSON.stringify(t)}`); };
const picture = async (name, sel = ".panel") => {
  await sleep(300);
  const over = await w.js(`(() => { const p = document.querySelector('${sel}'), b = p.getBoundingClientRect(); return [
    ...[...p.querySelectorAll('*')].filter((e) => !e.closest('svg,.sr-only') && !['INPUT','CANVAS'].includes(e.tagName) && getComputedStyle(e).display !== 'inline' && e.scrollWidth > e.clientWidth + 1).map((e) => 'wide ' + e.className + ' ' + e.textContent.slice(0, 40)),
    ...('${sel}' !== '.panel' ? [] : [...p.querySelectorAll('.dock-actions button, .type input, .p-head button')].filter((e) => { const r = e.getBoundingClientRect(); return r.bottom > b.bottom + 1 || r.right > b.right + 1 || r.top < b.top - 1 || r.bottom > innerHeight + 1 || r.top < 0; }).map((e) => 'outside ' + e.textContent)),
    ...('${sel}' === '.panel' && (b.top < 0 || b.height > 561) ? ['panel ' + b.top + ' ' + b.height] : [])].join(' | '); })()`);
  check(`nothing cut off: ${name}`, !over, over);
  writeFileSync(join(out, `${name}.png`), Buffer.from((await w.send("Page.captureScreenshot", { format: "png" })).result.data, "base64"));
  pictures.push(name);
};
const invoke = (c, a = {}) => w.js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(c)}, ${JSON.stringify(a)}).then((v) => JSON.stringify(v ?? null), (e) => "refused: " + e)`);
const connect = async () => { w = await attach("dodo"); await w.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 255, g: 255, b: 255, a: 1 } }); await sleep(800); };
const openPanel = async () => { await w.js(`window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "dodo://open-panel", payload: null })`); await sleep(500); };
const field = () => w.js("document.querySelector('[data-field]')?.value");
const once = async (name) => { const steps = await w.js("[...document.querySelectorAll('.steps li')].filter((l) => l.innerText.startsWith('Send the email')).length"); check(`${name}: "Send the email" shows once`, steps === 1, steps); };
/** A card that waits: the keyboard is on it and on no button, and Enter and Space there do nothing. */
const card = async (name, title, ...words) => {
  await until(title);
  await until("Waiting for you", 3000);
  await sleep(600);
  check(`${name}: the keyboard is on the card and not on a button`, (await at()) === "the card", await at());
  const before = mails.length + drafts.length + answers.length;
  await press("Enter", 150);
  await press("Space", 150);
  check(`${name}: Enter and Space there do nothing`, (await text()).includes(title) && mails.length + drafts.length + answers.length === before);
  await said(name, title, ...words);
  await picture(name);
};
const stored = () => execFileSync("cmdkey", ["/list"], { encoding: "latin1" }).split("\n").map((l) => l.match(/EsyPilot-Test\/.+/)?.[0].trim()).filter((t) => t?.includes(data.replace(/[\\/:]/g, "-")));

try {
  await connect();
  await openPanel();
  await push("Open Settings");
  const dodo = w, main = await attach("main");
  const inMain = async (f) => { w = main; try { return await f(); } finally { w = dodo; } };
  await inMain(async () => {
    await sleep(500);
    await invoke("provider_save_key", { key: "INVENTED-key" });
    const v = JSON.parse(await invoke("provider_test"));
    check("set up: the stand-in for Gemini is ready", v.ready, JSON.stringify(v));
  });

  await until("Ready");
  await openPanel();
  await type(MEETING);
  await until("EsyPilot needs your Gmail account to write emails.");
  await sleep(200);
  await said("01-connect", "Not finished", "no steps", "Connect it in Settings, then send your request again. It is still in the box.");
  check("01-connect: the request is back in the field, which has the keyboard", (await field()) === MEETING && (await at()) === "Type a task", await at());
  await picture("01-connect");
  await push("Connect Gmail");
  await inMain(async () => {
    for (let i = 0; i < 40 && await w.js("document.activeElement.id") !== "email"; i++) await sleep(50);
    check("Connect Gmail opens Settings at Email", (await w.js("document.activeElement.id")) === "email", await at());
    await invoke("gmail_connect", { id: ID, secret: SECRET });
    await invoke("gmail_name", { name: "Sam Reed" });
    check("set up: Gmail is connected", await until(`Connected as ${ME}`));
  });

  // Choosing, changing, Google's question, sending.
  await openPanel();
  await push("Send");
  await card("02-who", "Which Cecilia?", "Needs an answer", "cecilia@mossandhart.example", "c.hart@example.com", "From your Google contacts.", "Find Cecilia in your contacts", "Someone else");
  await push("Someone else");
  check("Someone else: a field with the keyboard in it", (await at()) === "Name or email address", await at());
  await type("marta@example");
  await until("That is not one complete email address.");
  await sleep(200);
  await picture("03-who-again");
  await push("Cecilia Moss");
  await card("04-card", "Send this email?", "Needs your OK", ME, "Cecilia Moss", "cecilia.moss@example.com", "the meeting moves to Friday at ten.", "Sam Reed", "Once sent, it can’t be called back.", "Show 2 earlier steps", "Change", "Keep as draft");
  await push("Change");
  check("Change: the keyboard is in the field", (await at()) === "Your change", await at());
  await said("05-change", "Needs an answer", "What should change?", "Write the email", "Back to the email");
  await picture("05-change");
  await push("Back to the email");
  check("back at the email, on the card", (await at()) === "the card" && (await text()).includes("Send this email?"), await at());
  await push("Change");
  await type("Yes, send it");
  await card("06-spoken", "Send this email?", "Saying it does not send it. Click Send when you have read it.");
  await push("Change");
  await type("say Friday at eleven");
  await card("07-new", "Send the new version?", "the meeting moves to Friday at eleven.");
  check("nothing has gone out", !mails.length && !answers.length);
  wait = 1500;
  await push("Send", 300);
  await until("Sending");
  await said("08-sending", "Sending", "Send the email", "The email is with Google and can’t be stopped now.");
  check("08-sending: no Stop and no Pause", await w.js("![...document.querySelectorAll('.p-head button')].some((b) => /Stop|Pause/.test(b.innerText + b.getAttribute('aria-label')))"));
  await once("08-sending");
  await picture("08-sending");
  await card("09-google", "Google asks once more", "You clicked Send. Google wants your yes too before it sends to anyone but you. In its own words:", "Allow EsyPilot to use send_message for these recipients?", "To: cecilia.moss@example.com", "Without your yes it is not sent.", "Allow once", "Don’t allow");
  check("09-google: no stars from Google's formatting, and no step twice", !(await text()).includes("**"));
  await push("More choices from Google");
  await said("10-google-more", "Always allow for these recipients", "Always allow this tool", "These only stop Google’s question. EsyPilot still waits for your click on Send, for every email.");
  await picture("10-google-more");
  check("still nothing has gone out", !mails.length);
  wait = 0;
  await push("Allow once");
  await until("Done");
  await sleep(300);
  await said("11-sent", "The email to Cecilia Moss was sent. If the address is wrong, a notice comes back to your Gmail inbox.", "Find Cecilia in your contacts", "Write the email", "Send the email");
  check("11-sent: the model's own words are not needed", !(await text()).includes("I did it."));
  await picture("11-sent");
  check("one email went out, as it was shown", mails.length === 1 && mails[0].to.join() === "cecilia.moss@example.com" && mails[0].body === `${HI("eleven")}\nSam Reed`, JSON.stringify(mails));

  await type("Tell Arch the meeting moves to Friday");
  await card("12-meant", "Did you mean Ben Archer?", "There is no Arch in your contacts.", "ben.archer@example.com", "Someone else");
  await push("Ben Archer");
  await until("Send this email?");
  await push("Keep as draft");
  await until("Done");
  await said("13-kept", "The email is in your Gmail drafts. Nothing was sent.", "You kept it as a draft", "2 steps");
  await picture("13-kept");
  check("it is a draft and was not sent", drafts.length === 1 && mails.length === 1);

  await type("Tell Marta the meeting moves to Friday");
  await until("What is Marta’s email address?");
  await sleep(300);
  check("14-nobody: the keyboard is in the field", (await at()) === "Email address", await at());
  await said("14-nobody", "Needs an answer", "There is no Marta in your contacts.");
  await picture("14-nobody");
  await type("marta@example.org");
  await until("Send this email?");
  fault = "refused";
  await push("Send");
  await until("Google asks once more");
  await push("Allow once");
  await card("15-refused", "It was not sent. Send it now?", "Google did not take it, so nothing was sent.", "marta@example.org");
  fault = "lost";
  await push("Send");
  await until("Google asks once more");
  await push("Allow once");
  await until("Not confirmed");
  await sleep(300);
  await said("16-unknown", "I don’t know whether it was sent, because Google’s answer got lost. Look in Gmail under Sent before you ask again.", "Result unknown", "Open Gmail");
  check("16-unknown: the request is not in the field again", (await field()) === "", await field());
  await once("16-unknown");
  await picture("16-unknown");
  await push("Open Gmail", 600);
  check("Open Gmail opens Gmail", opened.at(-1) === "https://mail.google.com/", opened.at(-1));

  await openPanel();
  const before = mails.length;
  await type(QUOTE);
  await card("17-long", "Send this email?", "Copy", "Ben Archer", "Quote spring order.pdf, 1.2 MB", "Scroll to read all of it.", "Show 4 earlier steps");
  check("the email is reached by keyboard", await tabTo("The email, scrolls"), await at());
  await press("End", 500);
  check("and scrolls to its end", await w.js("(() => { const e = document.querySelector('.mail'); return e.scrollTop + e.clientHeight >= e.scrollHeight - 2; })()"));
  await push("Show 4 earlier steps");
  await said("the earlier steps open by keyboard", "Find Cecilia Hart in your contacts", "Write the email");
  await picture("18-long-steps");
  await push("Send");
  await until("Google asks once more");
  await push("Don’t allow");
  await until("Not finished");
  await said("19-said-no", "Not done, because you said no: Send the email.", "You said no");
  await once("19-said-no");
  await picture("19-said-no");
  await sleep(500);
  check("Google heard the no and nothing went out", answers.at(-1) === "DENY_ONCE" && mails.length === before, answers.join());

  await type("Tell Maximiliana about the frames");
  await until("Which Maximiliana?");
  await sleep(300);
  await picture("20-worst-names");
  await push(`${WORST} 11`);
  await until("Send this email?");
  await picture("21-worst-email");
  await push("Stop");
  await until("Stopped");
  check("Stop at the email sends nothing", mails.length === before);

  // The person has cancelled the sign-in at Google.
  [pass, token] = [null, ""];
  await type("Tell Ben the meeting moves to Friday");
  await until("Google no longer accepts EsyPilot’s sign-in to your Gmail.");
  await sleep(200);
  await said("22-sign-in", "Not finished", "Sign in again in Settings, then send your request again. It is still in the box.");
  await picture("22-sign-in");
  await push("Sign in again");
  await inMain(async () => check("Settings knows it too", await until("Google no longer accepts this sign-in.") && await until(`Was connected as ${ME}`)));
  await openPanel();
  await push("Send");
  await until("no steps");
  await said("the next request is told at once", "Google no longer accepts EsyPilot’s sign-in to your Gmail.", "no steps");
  await inMain(async () => { await invoke("gmail_connect"); check("signed in again", await until(`\nConnected as ${ME}`)); });

  // Killed while Google has the email.
  await openPanel();
  await push("Send");
  await until("Send this email?");
  await push("Send");
  await until("Google asks once more");
  wait = 6000;
  await push("Allow once", 700);
  await until("Sending");
  app.kill();
  await sleep(1500);
  const out2 = mails.length;
  app = start();
  await connect();
  await until("Interrupted");
  await said("23-closed", "EsyPilot closed while the email was being sent, so I don’t know whether it was sent.", "Result unknown", "Open Gmail");
  await once("23-closed");
  await picture("23-closed");
  await sleep(5500);
  check("and it is not sent again", mails.length <= out2 + 1, mails.length);
} catch (e) {
  check("ran to the end", false, e.stack);
} finally {
  app.kill(); // only the process started above
  g.close();
  m.close();
  await sleep(1500);
  for (const t of stored()) execFileSync("cmdkey", [`/delete:"${t}"`], { windowsVerbatimArguments: true, stdio: "ignore" }); // this run's own invented codes
}

// ---- what got out
const all = sent.map((s) => s.body).join("\n"), typed = ["marta@example.org", "marta@example"];
check("Gemini saw the two email tools once Gmail was connected, and one before", sent[0]?.tools === 21 && sent.some((s) => s.tools === 22), sent.map((s) => s.tools).join());
check("Gemini never saw an address the person did not type", !contacts.some((c) => all.includes(c.email)) && !all.includes(ME));
const kept = db((d) => ["task", "task_step", "task_approval", "task_change"].map((t) => JSON.stringify(d.prepare(`SELECT * FROM ${t}`).all())).join("\n"));
const logged = readdirSync(join(data, "logs")).map((f) => readFileSync(join(data, "logs", f), "utf8")).join("");
for (const [where, t] of [["database", kept], ["log", logged]]) check(`no address, subject or text in the ${where}`, t.length > 500 && ![...contacts.map((c) => c.email), ...typed, "Meeting on Friday", "Best wishes", "the person said"].some((x) => t.includes(x)));
check("nothing of this run is left in Credential Manager", !stored().length);
writeFileSync(join(out, "result.json"), JSON.stringify({ results, pictures }, null, 1));
const bad = results.filter((r) => !r.ok).length;
console.log(`${results.length - bad} of ${results.length} passed`);
process.exit(bad ? 1 : 0);
