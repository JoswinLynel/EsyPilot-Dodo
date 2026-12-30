// Drives the task panel in the real app by keyboard alone through every state that was drawn for it (Milestone 4 plan,
// step 6), with scripted tasks, and takes a picture of each. It also checks the lists of permissions in Settings.
// Nothing is sent anywhere and no app is touched: this checks the panel and says nothing about real tasks.
//   node scripts/panel-check.mjs <EsyPilot.exe> <empty output folder>
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

const [exe, outArg] = process.argv.slice(2);
if (!exe || !outArg) { console.error("usage: node panel-check.mjs <EsyPilot.exe> <empty output folder>"); process.exit(2); }
const out = resolve(outArg), data = join(out, "data");
if (existsSync(out) && readdirSync(out).length) { console.error(`${out} is not empty`); process.exit(2); }
mkdirSync(data, { recursive: true });
const tasks = join(dirname(fileURLToPath(import.meta.url)), "panel-tasks.json");

const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail: String(detail) }); console.log(`${ok ? "pass" : "FAIL"}  ${name}${!ok && detail !== "" ? `  (${detail})` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const port = 9300 + (process.pid % 600);
const start = () => spawn(exe, ["--show-tasks", tasks, "--minimized"], { env: { ...process.env, ESYPILOT_DATA_DIR: data, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });

async function attach(page) {
  for (let i = 0; i < 100; i++) {
    const list = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
    const t = list.find((t) => t.type === "page" && /tauri\.localhost/.test(t.url) && /dodo\.html/.test(t.url) === (page === "dodo"));
    if (t) {
      const ws = new WebSocket(t.webSocketDebuggerUrl), waiting = new Map();
      await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
      let n = 0;
      ws.onmessage = (m) => { const v = JSON.parse(m.data); if (v.id) { waiting.get(v.id)?.(v); waiting.delete(v.id); } };
      const send = (method, params = {}) => new Promise((r) => { waiting.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); });
      const js = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails)); return r.result.result.value; };
      return { send, js };
    }
    await sleep(200);
  }
  throw new Error(`no ${page} window`);
}

// Started once to make its database, so that the run itself says nothing aloud.
let app = start(), w;
for (let i = 0; i < 100 && !existsSync(join(data, "esypilot.db")); i++) await sleep(100);
await sleep(2000);
app.kill();
await sleep(1000);
{
  const db = new DatabaseSync(join(data, "esypilot.db"));
  db.prepare("INSERT INTO settings (key, value) VALUES ('speak', 'false') ON CONFLICT(key) DO UPDATE SET value = 'false'").run();
  db.close();
}
app = start();
const text = () => w.js("document.querySelector('.panel, .main')?.innerText ?? ''");
const until = async (what, ms = 8000) => { const end = Date.now() + ms; let t; do { t = await text(); if (t.includes(what)) return true; await sleep(40); } while (Date.now() < end); console.log(`waited for "${what}", saw:\n${t}`); return false; };
const codes = { Tab: 9, Enter: 13, Escape: 27, Space: 32, ArrowDown: 40, End: 35 };
const press = async (key, wait = 80, modifiers = 0) => {
  const k = { key: key === "Space" ? " " : key, code: key, windowsVirtualKeyCode: codes[key], modifiers };
  await w.send("Input.dispatchKeyEvent", { type: "keyDown", ...k, ...(key === "Enter" ? { text: "\r" } : key === "Space" ? { text: " " } : {}) });
  await w.send("Input.dispatchKeyEvent", { type: "keyUp", ...k });
  await sleep(wait);
};
const at = () => w.js("(() => { const e = document.activeElement; return e.matches('.dock') ? 'the card' : e.matches('.panel') ? 'the panel' : e.matches('.holds') ? 'the text' : e.getAttribute('aria-label') || e.innerText || e.tagName; })()");
const tabTo = async (what) => { for (let i = 0; i < 12; i++) { if ((await at()).trim() === what) return true; await press("Tab"); } return false; };
const emit = (event, payload) => w.js(`window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: ${JSON.stringify(event)}, payload: ${JSON.stringify(payload ?? null)} })`);
const open = async () => { await emit("dodo://open-panel"); await sleep(500); };
const picture = async (name, sel = ".panel") => {
  await sleep(250);
  // Cut off: text wider than its box, or buttons outside the panel or the window.
  const over = await w.js(`(() => { const p = document.querySelector('${sel}'), b = p.getBoundingClientRect(); return [
    ...[...p.querySelectorAll('*')].filter((e) => !e.closest('svg,.sr-only') && !['INPUT','CANVAS'].includes(e.tagName) && getComputedStyle(e).display !== 'inline' && e.scrollWidth > e.clientWidth + 1).map((e) => 'wide ' + e.className + ' ' + e.textContent.slice(0, 40)),
    ...('${sel}' !== '.panel' ? [] : [...p.querySelectorAll('button:not(.steps button), input')]).filter((e) => { const r = e.getBoundingClientRect(); return r.bottom > b.bottom + 1 || r.right > b.right + 1 || r.top < b.top - 1 || r.bottom > innerHeight + 1 || r.top < 0; }).map((e) => 'outside ' + e.textContent),
    ...('${sel}' === '.panel' && (b.top < 0 || b.height > 561) ? ['panel ' + b.top + ' ' + b.height] : [])].join(' | '); })()`);
  check(`nothing cut off: ${name}`, !over, over);
  const r = await w.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(out, `${name}.png`), Buffer.from(r.result.data, "base64"));
};
/** Types a request into the field, which must have the keyboard, and sends it with Enter. */
const ask = async (request) => {
  await w.js("document.activeElement.select?.()");
  await w.send("Input.insertText", { text: request });
  await press("Enter");
};
const said = async (name, ...all) => { const t = await text(); const miss = all.filter((a) => !t.includes(a)); check(name, !miss.length, `missing ${JSON.stringify(miss)} in ${JSON.stringify(t)}`); };
/** Reaches a button with Tab and presses it. */
const push = async (button) => { await sleep(520); const there = await tabTo(button); check(`keyboard reaches "${button}"`, there, await at()); await press("Enter", 150); };
const card = async (name, request, ...words) => {
  await ask(request);
  await until(words[0]);
  await until("Waiting for you", 3000);
  await sleep(150);
  check(`${name}: the keyboard is on the card and not on a button`, (await at()) === "the card", await at());
  await said(name, ...words);
  await picture(name);
};
const connect = async () => { w = await attach("dodo"); await w.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 255, g: 255, b: 255, a: 1 } }); await sleep(800); };

try {
  await connect();
  check("closed at the start", !(await text()));
  await open();
  check("opened by the shortcut, the field has the keyboard", (await at()) === "Type a task", await at());
  await said("01-rest", "Ready", "Nothing running", "EsyPilot asks before it sends, deletes or replaces something.", "to talk");
  await picture("01-rest");
  await emit("assistant://state", "speaking");
  await picture("01b-speaking");
  await emit("assistant://state", "listening");
  await until("Listening");
  await said("02-listening", "Let go when you have finished", "The microphone is open only while you hold the keys.");
  await picture("02-listening");
  await emit("assistant://state", "hearing");
  await until("One moment");
  await said("02b-hearing", "Turning your speech into text", "The microphone is closed. This happens on this PC.");
  await picture("02b-hearing");
  await emit("assistant://state", "idle");
  await emit("voice://said", { text: "", problem: "EsyPilot heard no words. Hold the keys while you speak, and check that the microphone is not muted." });
  await until("heard no words");
  check("no words: the field is empty", (await w.js("document.querySelector('[data-field]').value")) === "");
  await picture("02c-no-words");
  await emit("voice://said", { text: "Open Excel and", problem: "EsyPilot listens for up to a minute at a time, and that has passed. This is what it heard. Send it, or change it first." });
  await until("up to a minute");
  check("words that started nothing are in the field", (await w.js("document.querySelector('[data-field]').value")) === "Open Excel and");
  await picture("02d-words-kept");
  await press("Escape", 200);
  await open();
  check("closing the panel clears them", !(await text()).includes("up to a minute") && (await w.js("document.querySelector('[data-field]').value")) === "");
  await w.js("window.__TAURI_INTERNALS__.invoke('task_start', { request: 'Wait for me', heard: true })");
  await until("Starting");
  await said("03-heard", "Heard on this PC. The recording is not kept or sent.", "Stop and change the words");
  await picture("03-heard");
  await push("Stop and change the words");
  await until("Stopped");
  check("the words are back in the field, which has the keyboard", (await at()) === "Type a task" && (await w.js("document.activeElement.value")) === "Wait for me", await at());

  const HOURS = "Fill in Monday’s hours in my timesheet";
  await ask(HOURS);
  await until("Fill in cell C4 in Excel");
  await said("04-working", "Working", "Excel, 0:0", "Look in Documents", "Open Timesheet.xlsx", "Check the total", "Stop", "Esc");
  check("the step under way is marked, the next one is not", await w.js("document.querySelector('.steps .now')?.innerText.includes('C4') && document.querySelector('.steps .wait')?.innerText.includes('Check the total')"));
  await picture("04-working");
  await press("Escape", 650);
  check("Esc once hides the panel", !(await text()));
  await open();
  check("and the task goes on", (await text()).includes("Working") || (await text()).includes("Done"));
  await until("Done");
  await said("17-done", "Monday now shows 7.5 hours", "0:0", "4 steps", "Read cell C9 in Excel");
  check("the field for the next task is empty and has the keyboard", (await at()) === "Type another task" && (await w.js("document.activeElement.value")) === "", await at());
  await picture("17-done");
  await press("Escape", 200);
  await open();
  await said("closing a finished task leaves the panel at rest", "Nothing running");

  await ask("Fill in my timesheet");
  await until("Needs an answer");
  await sleep(200);
  check("a question: the keyboard is in its field", (await at()) === "Your answer", await at());
  await said("05-question", "Which timesheet do you mean?", "There are two in Documents", "Waiting for you, 0:0", "Open the timesheet");
  await picture("05-question");
  await emit("assistant://state", "listening");
  await until("Let go when you have finished");
  await said("05b-question-by-voice", "Which timesheet do you mean?");
  await picture("05b-question-by-voice");
  await emit("assistant://state", "idle");
  await until("Needs an answer");
  await sleep(200);
  check("after listening the keyboard is in the answer again", (await at()) === "Your answer", await at());
  await w.send("Input.insertText", { text: "The one from 2026" });
  await press("Enter");
  check("the answer is taken", await until("Timesheet 2026.xlsx is open."));

  await card("06-app", "Read my timesheet", "Let EsyPilot use Excel?", "Needs your OK", "Text in Excel’s window will be sent to Google.", "excel.exe", "For this task", "Always", "Don’t allow");
  await press("Enter", 300);
  await press("Space", 300);
  check("Enter and Space on the card approve nothing", (await text()).includes("Let EsyPilot use Excel?"));
  await push("Always");
  check("Always lets it go on", await until("The week’s total is 37.5 hours."));
  await card("07-folder", "Find my timesheet", "Let EsyPilot look in Documents?", "Names of files there will be sent to Google.", "C:\\Users\\Sam\\Documents");
  await push("For this task");
  await until("It is Timesheet.xlsx in Documents.");

  await card("08-approve", "Tell Maya the samples arrive on Thursday", "Press Send in Thunderbird?", "maya.lind@example.com", "Hi Maya, the samples arrive on Thursday.", "This may not be possible to undo.");
  await w.js("document.querySelector('.dock-actions .btn').click()"); // the card has been up for longer than half a second
  await until("The message to Maya is sent.");
  await card("20-first", "Write to Maya about Thursday, then ask me", "Press Send in Thunderbird?");
  await push("Don’t press");
  await until("Not finished");
  await said("20-said-no", "The message is still open there.", "You said no");
  check("after a no the field is empty", (await w.js("document.querySelector('[data-field]').value")) === "");
  await picture("20-said-no");

  await card("09-long", "Send Maya the delivery details", "Press Send in Thunderbird?", "Scroll to read all of it. This may not be possible to undo.", "Show 3 earlier steps", "I will move it to Friday.");
  await press("Tab");
  for (let i = 0; i < 12 && (await at()) !== "the text"; i++) await press("Tab");
  check("the long text is reached by keyboard", (await at()) === "the text", await at());
  await press("End", 500);
  check("and scrolls to its end", await w.js("(() => { const e = document.querySelector('.holds'); return e.scrollTop + e.clientHeight >= e.scrollHeight - 2; })()"));
  check("the buttons stay in view", await w.js("document.querySelector('.dock-actions').getBoundingClientRect().bottom <= innerHeight"));
  await push("Press Send");
  await until("The message to Maya is sent.");

  await card("10-replace", "Correct Monday’s hours", "Replace the text in cell C4?", "6.5", "7.5", "Replace", "Keep it");
  await push("Replace");
  await until("Cell C4 now shows 7.5.");
  await card("11-behind", "Type Monday’s hours", "Excel is behind another window", "Needs you", "EsyPilot types only into the window in front.");
  await push("Bring Excel forward");
  await until("Cell C4 now shows 7.5.");
  await card("12-mouse", "Turn on the ruler in Paint", "May I use your mouse for one click?", "Your pointer moves there for a moment and then back.", "Don’t click");
  await push("Click it once");
  await until("The ruler is on.");

  await ask("Type Tuesday’s hours");
  await until("You used the keyboard or mouse");
  await sleep(200);
  await said("13-touched", "Paused", "so far", "So EsyPilot let go at once.", "Stopped part-way");
  await picture("13-touched");
  await push("Continue");
  await until("Cell C5 now shows 8.");
  await ask(HOURS);
  await until("Fill in cell C4 in Excel");
  await push("Pause");
  check("Pause says it is on its way", (await text()).includes("Pausing") || (await text()).includes("Paused"));
  await until("so far");
  await said("14-paused", "Paused", "Check the total", "Continue");
  await picture("14-paused");
  await push("Continue");
  await until("Done");
  await ask("Save my shopping list as a note");
  await until("The same step did not work twice");
  await sleep(200);
  await said("15-twice", "You can do this step yourself and then let EsyPilot go on.", "Did not work, tried twice");
  await picture("15-twice");
  await push("Continue");
  await until("The list is saved.");
  await ask("Rename the holiday photos by date");
  await until("This task has reached its limit of 6 steps");
  await sleep(200);
  await said("16-limit", "Going on allows 6 more and uses more of your", "Rename the other 12", "Show 2 earlier steps");
  await picture("16-limit");
  await push("Show 2 earlier steps");
  await said("the earlier steps open by keyboard", "Rename IMG_2031.jpg");
  await push("Go on");
  await until("All photos are renamed.");

  await ask("Keep my shopping list as a note");
  await until("so check it in the app");
  await said("18-unsure", "The list is in Notepad, and EsyPilot pressed Save.", "EsyPilot could not see that the last step worked, so check it in the app.", "Press Save in Notepad");
  await picture("18-unsure");
  const LAST = "Fill in last month’s hours";
  await ask(LAST);
  await until("There is no timesheet for last month");
  await said("19-not-finished", "Not finished", "1 step");
  check("the request is back in the field", (await w.js("document.querySelector('[data-field]').value")) === LAST);
  await picture("19-not-finished");

  await ask(HOURS);
  await until("Fill in cell C4 in Excel");
  await press("Escape", 120);
  await press("Escape", 300);
  check("Esc twice in the panel stops the task", await until("Stopped", 4500));
  await said("21-stopped", "No further step was started. The steps below are done and stay as they are.");
  await picture("21-stopped");

  for (const [request, name, words, button] of [["Add up my hours", "23-offline", "EsyPilot could not reach Google.", ""], ["Add up this week", "24-credit", "Your Gemini credits have run out.", "Add credits"], ["Add up last week", "25-key", "Google does not accept this key any more.", "Replace key"]]) {
    await ask(request);
    await until(words);
    await sleep(200);
    check(`${name}: the request is back in the field, which has the keyboard`, (await w.js("document.activeElement.value")) === request, await at());
    if (button) check(`${name}: "${button}" is there`, (await text()).includes(button));
    await picture(name);
  }

  await ask("Read the week’s total");
  await until("Needs your OK");
  await sleep(300);
  await picture("28-worst-names");
  // An answer to another card, or a second one, counts for nothing.
  check("an answer to an earlier card is refused", (await w.js("window.__TAURI_INTERNALS__.invoke('task_answer', { card: 0, said: 'yes', words: '' })")) === false);
  await push("Don’t press");
  await until("Not finished");

  // Capabilities: the panel can answer and stop, nothing more.
  const commands = { save_settings: { settings: {} }, permits_list: {}, permits_remove: { kind: "app", id: "x" }, provider_state: {}, provider_save_key: { key: "x" } };
  const refused = await w.js(`Promise.all(Object.entries(${JSON.stringify(commands)}).map(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a).then(() => c + " ALLOWED", String))).then((r) => r.join(" | "))`);
  check("the panel cannot change settings, permissions or the key", refused.split("not allowed").length === 6, refused);

  // The panel sends the person to the key in Settings, whose window is not open yet.
  await ask("Add up last week");
  await until("Replace key");
  await push("Replace key");
  const dodo = w;
  w = await attach("main");
  check("Replace key opens Settings at the AI provider", await until("AI provider") && await (async () => { for (let i = 0; i < 40; i++) { if (await w.js("document.activeElement.id === 'ai'")) return true; await sleep(50); } return false; })(), await at());
  check("nothing allowed yet", await until("No apps yet", 1000) && await until("No folders yet", 1000));
  await w.js("document.querySelector('[aria-label=\"Allowed apps\"]').scrollIntoView()");
  await picture("27-none", ".main");
  await w.js("document.querySelector('.card[aria-label=\"Voice\"]').scrollIntoView({ block: 'center' })");
  await picture("29-voice", ".main");
  const speak = () => w.js("document.querySelector('[role=switch][aria-label=\"Spoken replies\"]').getAttribute('aria-checked')");
  check("Spoken replies shows that it is off", (await speak()) === "false");
  await w.js("document.querySelector('.card[aria-label=\"Voice\"] .btn').focus()");
  await press("Tab");
  check("the switch is reached by keyboard", (await at()) === "Spoken replies", await at());
  await press("Space", 400);
  const saved = () => { const d = new DatabaseSync(join(data, "esypilot.db")); const v = d.prepare("SELECT value FROM settings WHERE key = 'speak'").get().value; d.close(); return v; };
  check("turning it on is saved", (await speak()) === "true" && saved() === "true", saved());
  await press("Space", 400);
  check("and off again", (await speak()) === "false" && saved() === "false", saved());
  await w.js("window.__TAURI_INTERNALS__.invoke('permits_remove', { kind: 'app', id: 'nothing' })");
  const db = new DatabaseSync(join(data, "esypilot.db"));
  const day = (d) => new Date(2026, 11, d).getTime();
  for (const [app, name, d] of [["excel.exe", "Excel", 29], ["notepad.exe", "Notepad", 28], ["explorer.exe", "File Explorer", 28]]) db.prepare("INSERT INTO app_grants (app, name, granted_ms, provider) VALUES (?, ?, ?, 'gemini')").run(app, name, day(d));
  for (const [path, d] of [["C:\\Users\\Sam\\Documents", 29], ["D:\\Projects", 28]]) db.prepare("INSERT INTO folder_grants (path, can_change, granted_ms, provider) VALUES (?, 0, ?, 'gemini')").run(path, day(d));
  await w.js("window.dispatchEvent(new Event('focus'))");
  check("the lists show what was allowed", await until("File Explorer", 2000) && await until("excel.exe, since 29 December", 100) && await until("C:\\Users\\Sam\\Documents, since 29 December", 100));
  await picture("26-allowed", ".main");
  await w.js("document.querySelector('[aria-label=\"Allowed apps\"] h2').focus()");
  for (let i = 0; i < 6 && (await at()) !== "Remove Excel"; i++) await press("Tab");
  check("Remove is reached by keyboard", (await at()) === "Remove Excel", await at());
  await press("Enter", 400);
  check("Remove removes that one only", !(await text()).includes("excel.exe") && (await text()).includes("notepad.exe") && db.prepare("SELECT COUNT(*) AS n FROM app_grants").get().n === 2);
  check("and the keyboard stays in the list", (await at()) === "Allowed apps", await at());
  db.close();
  w = dodo;

  // Killed during a step, started again: the panel says so by itself.
  await open();
  await ask(HOURS);
  await until("Fill in cell C4 in Excel");
  app.kill();
  await sleep(1500);
  app = start();
  await connect();
  check("after a restart the panel shows the interrupted task", await until("Interrupted"));
  await said("22-interrupted", "Today at", "its result is unknown", "Result unknown", HOURS);
  check("without taking the keyboard", !(await w.js("!!document.activeElement.closest('.panel')")), await at());
  await picture("22-interrupted");
  await open();
  await press("Escape", 300);
  await open();
  await said("and is gone once it was closed", "Nothing running");
} catch (e) {
  check("ran to the end", false, e.stack);
} finally {
  app.kill(); // only the process started above
  await sleep(1000);
}
writeFileSync(join(out, "results.json"), JSON.stringify(results, null, 1));
const bad = results.filter((r) => !r.ok);
console.log(`${results.length - bad.length} of ${results.length} passed`);
process.exit(bad.length ? 1 : 0);
