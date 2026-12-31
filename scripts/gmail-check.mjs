// Drives the Email card in the real app with the keyboard alone, through every state, against a stand-in for Google on
// this PC, and searches everything the app wrote or sent to its windows for the secret, the passes and the sign-in code.
// All of them are invented: this checks EsyPilot's side and says nothing about Google itself. No browser is opened and
// no email is written.
//   node scripts/gmail-check.mjs <EsyPilot.exe> <empty output folder>
import { createServer } from "node:http";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [exe, outArg] = process.argv.slice(2);
if (!exe || !outArg) { console.error("usage: node gmail-check.mjs <EsyPilot.exe> <empty output folder>"); process.exit(2); }
const out = resolve(outArg), data = join(out, "data");
if (existsSync(out) && readdirSync(out).length) { console.error(`${out} is not empty`); process.exit(2); }
mkdirSync(data, { recursive: true });

const ID = "123-invented.apps.googleusercontent.com", SECRET = `INVENTED-secret+${Date.now()}`, WRONG = `${SECRET}0`, ME = "test.account@example.com";
const secrets = [SECRET, WRONG, "INVENTED/pass", "INVENTED.token", "INVENTED/code"]; // the last three get a number behind them; the first is new in each run, as the test browser profile is kept
const forms = secrets.flatMap((k) => [k, encodeURIComponent(k), ...[0, 1, 2].map((n) => Buffer.from("x".repeat(n) + k).toString("base64").slice(n ? 4 : 0, -4))]);
const results = [], pictures = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail: String(detail) }); console.log(`${ok ? "pass" : "FAIL"}  ${name}${detail !== "" ? `  (${detail})` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- the stand-in for Google. `person` is what the person does on its page: "tick", "refuse" or nothing.
const SCOPES = ["openid", "email", ...["gmail.send", "gmail.drafts.create", "contacts.readonly"].map((s) => `https://www.googleapis.com/auth/${s}`)];
let person = "", without = "", mode = "ok", pass = null, token = "", n = 0;
const seen = [], opened = [], asked = new Map();
const back = async () => {
  const q = new URL(opened.at(-1)).searchParams, to = new URL(q.get("redirect_uri"));
  to.searchParams.set("state", q.get("state"));
  if (person === "refuse") to.searchParams.set("error", "access_denied");
  else { const code = `INVENTED/code${++n}`; asked.set(code, q.get("code_challenge")); to.searchParams.set("code", code); }
  await sleep(400);
  await fetch(to).then((r) => r.text(), () => {});
};
const server = createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", async () => {
    const url = new URL(req.url, "http://x"), json = (status, v) => { res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(v)); };
    if (url.pathname === "/opened") { opened.push(url.searchParams.get("u")); res.end(); if (person && opened.at(-1).includes("/auth?")) back(); return; }
    seen.push(req.url);
    await sleep(250);
    if (mode === "offline") return req.socket.destroy();
    const f = new URLSearchParams(body);
    if (url.pathname === "/revoke") { const ok = f.get("token") === pass; pass = null; return json(ok ? 200 : 400, ok ? {} : { error: "invalid_token" }); }
    if (url.pathname === "/token") {
      if (f.get("client_id") !== ID || f.get("client_secret") !== SECRET) return json(401, { error: "invalid_client" });
      const signIn = f.get("grant_type") === "authorization_code";
      if (signIn ? asked.get(f.get("code")) !== createHash("sha256").update(f.get("code_verifier")).digest("base64url") : f.get("refresh_token") !== pass) return json(400, { error: "invalid_grant" });
      if (signIn) pass = `INVENTED/pass${++n}`;
      token = `INVENTED.token${++n}`;
      const note = Buffer.from(JSON.stringify({ aud: ID, email: ME })).toString("base64url");
      return json(200, { access_token: token, expires_in: 3600, scope: SCOPES.filter((s) => !without || !s.endsWith(without)).join(" "), id_token: `e30.${note}.c2ln`, ...(signIn && { refresh_token: pass }) });
    }
    const said = (status, text, reason) => json(status, { jsonrpc: "2.0", id: 1, result: { isError: true, resultType: "complete", content: [{ type: "text", text }], ...(reason && { _meta: { "google.com/error": { code: status, details: [{ reason }] } } }) } });
    if (req.headers.authorization !== `Bearer ${token}` || mode === "notagent") return said(401, "Request had invalid authentication credentials.");
    if (mode === "notswitched") return said(403, "People API has not been used in project 123 before or it is disabled.");
    json(200, { jsonrpc: "2.0", id: 1, result: { resultType: "complete", content: [], structuredContent: {} } });
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));

// ---- the app, with its own data folder, credentials and browser profile
const port = 9300 + (process.pid % 600);
const start = () => spawn(exe, [], { env: { ...process.env, ESYPILOT_DATA_DIR: data, ESYPILOT_TEST_GOOGLE: `http://127.0.0.1:${server.address().port}`, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
async function attach(page) {
  for (let i = 0; i < 100; i++) {
    const list = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
    const t = list.find((t) => t.type === "page" && (page === "dodo" ? /dodo\.html/.test(t.url) : !/dodo\.html/.test(t.url) && /tauri\.localhost/.test(t.url)));
    if (t) {
      const ws = new WebSocket(t.webSocketDebuggerUrl), waiting = new Map();
      await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
      let i = 0;
      ws.onmessage = (m) => { const v = JSON.parse(m.data); if (v.id) { waiting.get(v.id)?.(v); waiting.delete(v.id); } };
      const send = (method, params = {}) => new Promise((r) => { waiting.set(++i, r); ws.send(JSON.stringify({ id: i, method, params })); });
      const js = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails)); return r.result.result.value; };
      return { send, js };
    }
    await sleep(200);
  }
  throw new Error(`no ${page} window`);
}

let app = start(), w, heard = "";
// Everything the core sends to the window: answers to commands, and events.
const listenIn = `(() => { window.__heard = []; const f = window.fetch; window.fetch = async (...a) => { const r = await f(...a); r.clone().text().then((t) => window.__heard.push(t)); return r; };
  const t = window.__TAURI_INTERNALS__; return t.invoke("plugin:event|listen", { event: "gmail", target: { kind: "Any" }, handler: t.transformCallback((e) => window.__heard.push(JSON.stringify(e))) }).then(() => true); })()`;
const card = () => w.js("document.querySelector('[aria-labelledby=email]')?.innerText ?? ''");
const until = async (what, ms = 12000) => { const end = Date.now() + ms; let t; do { t = await card(); if (t.includes(what)) return true; await sleep(60); } while (Date.now() < end); console.log(`waited for "${what}", saw:\n${t}`); return false; };
const codes = { Tab: 9, Enter: 13, Escape: 27 };
const at = async () => {
  for (let i = 0; i < 40 && await w.js("document.activeElement === document.body"); i++) await sleep(50);
  return w.js("(() => { const e = document.activeElement; return e.id || e.innerText || e.getAttribute('aria-label') || e.tagName; })()");
};
const press = async (key, modifiers = 0) => {
  if (key === "Enter") await at();
  const k = { key, code: key, windowsVirtualKeyCode: codes[key], modifiers };
  await w.send("Input.dispatchKeyEvent", { type: "keyDown", ...k, ...(key === "Enter" ? { text: "\r" } : {}) });
  await w.send("Input.dispatchKeyEvent", { type: "keyUp", ...k });
  await sleep(80);
};
const tabTo = async (what) => { for (let i = 0; i < 60; i++) { if ((await at()).trim() === what) return true; await press("Tab"); } console.log(`never reached "${what}"`); return false; };
const go = async (what) => { const there = await tabTo(what); if (there) await press("Enter"); return there; };
const focus = async (what) => { for (let i = 0; i < 40; i++) { if ((await at()).trim() === what) return true; await sleep(50); } return false; };
const type = (t) => w.send("Input.insertText", { text: t });
const picture = async (name) => {
  for (const [suffix, width, height] of [["", 1120, 1010], ["-narrow", 844, 1100]]) {
    await w.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
    await w.js("document.querySelector('[aria-labelledby=email]').scrollIntoView({ block: 'start' })");
    await sleep(250);
    const over = await w.js("[...document.querySelectorAll('[aria-labelledby=email] *')].filter((e) => !e.closest('svg,.sr-only') && e.tagName !== 'INPUT' && !['inline', 'contents'].includes(getComputedStyle(e).display) && e.scrollWidth > e.clientWidth + 1).map((e) => e.className + ': ' + e.textContent.slice(0, 40)).join(' | ')");
    if (over) check(`nothing cut off: ${name}${suffix}`, false, over);
    writeFileSync(join(out, `${name}${suffix}.png`), Buffer.from((await w.send("Page.captureScreenshot", { format: "png" })).result.data, "base64"));
    pictures.push(name + suffix);
  }
  await w.send("Emulation.clearDeviceMetricsOverride");
};
const collect = async () => { heard += (await w.js("window.__heard.join('\\n') + document.documentElement.outerHTML + [...document.querySelectorAll('input')].map((i) => i.value).join('\\n') + JSON.stringify(localStorage) + JSON.stringify(sessionStorage)")) + "\n"; };
const settings = async () => { w = await attach("main"); await sleep(600); await w.js(listenIn); await go("Settings"); await until("Gmail"); };
const restart = async () => { await collect(); app.kill(); await sleep(1500); app = start(); await settings(); };
const stored = () => execFileSync("cmdkey", ["/list"], { encoding: "latin1" }).split("\n").map((l) => l.match(/EsyPilot-Test\/.+/)?.[0].trim()).filter((t) => t?.includes(data.replace(/[\\/:]/g, "-")));
const fill = async (id, secret) => { await focus("gm-id"); await type(id); await press("Tab"); await type(secret); await press("Tab"); await press("Tab"); await press("Enter"); };

try {
  await settings();
  check("first: not connected, says what it can and cannot do", await until("Not connected") && (await card()).includes("Read your inbox, your sent emails or your drafts."));
  await picture("first");
  check("first: Google was asked nothing", !seen.length && !opened.length);

  await go("gm-connect");
  check("codes: the form opens with the focus in it", await focus("gm-id"));
  await picture("codes");
  await press("Escape");
  check("codes: Escape goes back", await focus("gm-connect"));
  await press("Enter");
  await fill(SECRET, ID);
  check("swapped codes are refused here, not at Google", await until("These are not the two codes.") && !seen.length && !opened.length && !stored().length);

  await fill(ID, SECRET);
  check("waiting: says so, with Stop", await until("Waiting for you in your browser") && await focus("gm-stop"));
  await picture("browser");
  const page = new URL(opened[0]).searchParams;
  check("Google's page is asked for exactly these permissions", page.get("scope") === SCOPES.join(" ") && page.get("code_challenge_method") === "S256" && /^http:\/\/127\.0\.0\.1:\d+$/.test(page.get("redirect_uri")), page.get("scope"));
  check("Open it again opens the same page", await go("Open it again") && (await sleep(400), opened.length === 2 && opened[0] === opened[1]));
  const twice = await w.js("window.__TAURI_INTERNALS__.invoke('gmail_connect', {}).then(() => 'ALLOWED', String)");
  check("one sign-in at a time", twice.includes("still talking to Google"), twice);
  await go("gm-stop");
  check("Stop ends the wait", await until("Not connected") && await focus("gm-connect") && (await card()).includes("Use other codes"));

  person = "refuse";
  await press("Enter");
  check("no at Google: said, not connected", await until("You did not allow it on Google’s page, so Gmail is not connected."));
  await picture("declined");
  person = "tick";
  await go("Use other codes");
  await fill(ID, WRONG);
  check("refused codes: said, form open again and empty", await until("Google did not accept the two codes.") && await focus("gm-id") && await w.js("[...document.querySelectorAll('#gm-id, #gm-secret')].every((i) => !i.value)"));
  check("refused codes are not kept", !stored().length, stored().join(" "));
  await picture("refused");

  without = "gmail.send";
  await fill(ID, SECRET);
  check("sending not ticked: said, and given back to Google", await until("Emails not allowed") && pass === null && stored().length === 2, stored().length);
  await picture("unticked");
  without = "";
  mode = "notagent";
  await press("Enter");
  check("registration not for AI programs: said with a way on", await until("Use this client for an AI-powered agent") && (await card()).includes("Try again"));
  await picture("not-agent");
  mode = "notswitched";
  await go("Try again");
  check("a service that is not switched on: said", await until("a service is not switched on"));
  await go("Open Google’s page");
  await sleep(400);
  check("Open Google's page opens the registration", opened.at(-1) === "https://console.cloud.google.com/auth/clients", opened.at(-1));
  mode = "ok";
  await go("Try again");
  for (let i = 0; i < 100 && (await card()).includes("Google says"); i++) await sleep(60);
  check("Try again: connected", (await card()).includes(`Connected as ${ME}`) && (await card()).includes("Contacts allowed") && !(await card()).includes("Google says"));
  check("three things are in Credential Manager", stored().length === 3, stored().length);
  await picture("ready");

  await tabTo("gm-name");
  check("name: Save waits for a change", await w.js("document.querySelector('#gm-name').form.querySelector('button').disabled"));
  await type("  Sam   Reed ");
  await press("Enter");
  await sleep(400);
  check("name: saved, tidied", await w.js("document.querySelector('#gm-name').value === 'Sam Reed' && document.querySelector('#gm-name').form.querySelector('button').disabled"));

  mode = "offline";
  await restart();
  await sleep(1500);
  const text = await card();
  check("after a restart without the internet: still connected, no alarm", text.includes(`Connected as ${ME}`) && !text.includes("could not reach") && await w.js("document.querySelector('#gm-name').value") === "Sam Reed");
  mode = "ok";
  without = "contacts.readonly";
  await restart();
  check("contacts withdrawn: said", await until("Contacts not allowed") && (await card()).includes("only to addresses you type yourself"));
  await picture("contacts");
  without = "";
  await go("gm-connect");
  check("Allow contacts signs in again without the codes", await until("Contacts allowed"));

  pass = null; // cancelled at Google
  await restart();
  check("a cancelled sign-in: said", await until(`Was connected as ${ME}`) && await until("Google no longer accepts this sign-in."));
  await picture("again");
  await go("gm-connect");
  check("Sign in again works", await until(`\nConnected as ${ME}`) && await until("Contacts allowed"));

  await go("gm-leave");
  check("Disconnect asks first, with Cancel chosen", await until("Disconnect Gmail?") && await focus("gm-keep"));
  await picture("leave");
  await press("Enter");
  check("Cancel keeps it", await focus("gm-leave") && pass !== null && stored().length === 3);
  await press("Enter");
  await focus("gm-keep");
  mode = "offline";
  await press("Tab");
  await press("Enter");
  check("Google not reached: deleted here and told", await until("could not reach Google to cancel its access") && stored().length === 2, stored().length);
  await picture("left");
  await go("Open Google’s page");
  await sleep(400);
  check("the page to cancel it there", opened.at(-1) === "https://myaccount.google.com/connections", opened.at(-1));
  mode = "ok";
  await go("gm-connect");
  await until("Contacts allowed");
  await go("gm-leave");
  await focus("gm-keep");
  await press("Tab");
  await press("Enter");
  check("Disconnect: cancelled at Google, the codes stay", await until("Not connected") && pass === null && stored().length === 2 && await focus("gm-connect"));

  const dodo = await attach("dodo");
  const commands = { gmail_state: {}, gmail_check: {}, gmail_connect: {}, gmail_stop: {}, gmail_name: { name: "x" }, gmail_disconnect: {}, gmail_page: { page: "x" } };
  const refused = await dodo.js(`Promise.all(Object.entries(${JSON.stringify(commands)}).map(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a).then(() => c + " ALLOWED", (e) => String(e)))).then((r) => r.join(" | "))`);
  check("Dodo's window can use none of it", refused.split("not allowed").length === 8, refused.slice(0, 160));
  const pages = await w.js("Promise.all(['https://example.com', 'signin'].map((page) => window.__TAURI_INTERNALS__.invoke('gmail_page', { page }).then(() => 'OPENED', String))).then((r) => r.join(' | '))");
  check("only the card's own pages open", pages.includes("does not know") && pages.includes("no longer waiting"), pages);
  await collect();
} catch (e) {
  check("ran to the end", false, e.stack);
} finally {
  app.kill(); // only the process started above
  server.close();
  await sleep(2000);
  for (const t of stored()) execFileSync("cmdkey", [`/delete:"${t}"`], { windowsVerbatimArguments: true, stdio: "ignore" }); // this run's own invented codes
}

// ---- the search
const needles = forms.flatMap((f) => [Buffer.from(f), Buffer.from(f, "utf16le")]);
const found = [], unread = [];
let files = 0;
const search = (dir) => {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) { search(p); continue; }
    try { const b = readFileSync(p); files++; if (needles.some((n) => b.includes(n))) found.push(p); } catch { unread.push(p); }
  }
};
search(data);
const profile = join(process.env.LOCALAPPDATA, `${JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url))).identifier}.selftest`);
if (existsSync(profile)) search(profile);
const logged = readdirSync(join(data, "logs")).map((f) => readFileSync(join(data, "logs", f), "utf8")).join("");
check("no secret in any file of the app or its browser profile", files > 5 && !found.length && !unread.length, `${files} files, found ${found.join(", ") || "none"}, unreadable ${unread.length}`);
check("no secret came back to the window", heard.includes(`"address":"${ME}"`) && !forms.some((f) => heard.includes(f)), `${heard.length} characters searched`);
check("the address is not in the log", logged.includes("gmail: signed in") && !logged.includes(ME));
check("the search itself works", needles.some((n) => Buffer.from(`a${SECRET}b`).includes(n)) && forms.some((f) => Buffer.from(`zz${SECRET}`).toString("base64").includes(f)));
check("no secret in an address", !seen.some((u) => forms.some((f) => u.includes(f))), `${seen.length} requests`);
check("nothing of this run is left in Credential Manager", !stored().length);
writeFileSync(join(out, "result.json"), JSON.stringify({ results, pictures }, null, 1));
const bad = results.filter((r) => !r.ok).length;
console.log(`${results.length - bad} passed, ${bad} failed`);
process.exit(bad ? 1 : 0);
