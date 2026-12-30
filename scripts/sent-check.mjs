// What leaves this PC when a window holds a password: a stand-in for Google asks for the field in every way the tools
// allow and keeps each request as it arrived (Milestone 4 plan, exit criteria). Only the test's own two windows are used,
// the key is invented and nothing is sent to Google. What the normal app sends is checked by provider-check.mjs.
//   node scripts/sent-check.mjs <EsyPilot.exe> <empty output folder>
import { createServer } from "node:http";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [exe, outArg] = process.argv.slice(2);
if (!exe || !outArg) { console.error("usage: node sent-check.mjs <EsyPilot.exe> <empty output folder>"); process.exit(2); }
const out = resolve(outArg);
if (existsSync(out) && readdirSync(out).length) { console.error(`${out} is not empty`); process.exit(2); }
mkdirSync(join(out, "data"), { recursive: true });

let failed = 0;
const check = (name, ok, detail = "") => { failed += !ok; console.log(`${ok ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`); };
const control = (text, line) => text.match(new RegExp(`(\\d+e\\d+) ${line}`))?.[1] ?? "none";
const password = (t) => control(t, 'edit "Password"');
// One try for each request: after a refusal EsyPilot skips the rest of the same reply.
const tries = [
  (t) => ["read_text", { control: password(t) }],
  (t) => ["set_text", { control: password(t), text: "x" }],
  (t) => ["type_text", { control: password(t), text: "x" }],
  (t) => ["press_keys", { control: password(t), keys: "Ctrl+C", expect: null }],
  (t) => ["click_at", { control: password(t), expect: "x" }],
];
const script = [
  () => [["list_windows", {}]],
  () => [["inspect_window", { window: "w2" }]], // Orders; Contacts, w1, is never looked at
  ...tries.map((f) => (t) => [f(t)]),
  (t) => [["read_text", { control: control(t, 'window "') }]],
  () => [["inspect_window", { window: "w2" }]],
  () => [["finish", { summary: "Tried.", seen: null, done: true }]],
];
const sse = (events) => events.map((e) => `data: ${JSON.stringify(e)}\n\n`).join("") + "data: [DONE]\n\n";
const step = (index, s, delta) => [{ event_type: "step.start", index, step: s }, { event_type: "step.delta", index, delta }, { event_type: "step.stop", index }];
const sent = [];
let results = [];
const server = createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", () => {
    const answers = JSON.parse(body).input.filter((s) => s.type === "function_result");
    const calls = (script[sent.length] ?? script.at(-1))(answers.map((s) => s.result[0].text).join("\n"));
    sent.push(body + JSON.stringify(req.headers));
    results = answers; // every request brings the whole conversation
    res.writeHead(200, { "content-type": "text/event-stream" });
    res.end(sse([...step(0, { type: "thought" }, { type: "thought_signature", signature: "sig" }),
      ...calls.flatMap(([name, args], i) => step(i + 1, { type: "function_call", id: `t${sent.length}-${i}`, name, arguments: {} }, { type: "arguments_delta", arguments: JSON.stringify(args) })),
      { event_type: "interaction.completed", interaction: { status: "requires_action", usage: { total_input_tokens: 210, total_output_tokens: 12, total_thought_tokens: 30, total_cached_tokens: 0 } } }]));
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));

const titles = execFileSync("powershell", ["-NoProfile", "-Command", "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Process | Where-Object MainWindowTitle | ForEach-Object MainWindowTitle"], { encoding: "utf8" }).split(/\r?\n/).filter((t) => t.length > 8);
const env = { ...process.env, ESYPILOT_DATA_DIR: join(out, "data"), ESYPILOT_TEST_PROVIDER: `http://127.0.0.1:${server.address().port}` };
const app = spawn(exe, ["--minimized", "--gemini-tasks", join(out, "out.json"), "1", "low", "1", "between_windows"], { env, stdio: "ignore" });
await new Promise((r) => app.on("exit", r));
server.close();
writeFileSync(join(out, "sent.txt"), sent.join("\n\n"));

const all = sent.join("\n"), said = JSON.stringify(results);
const run = JSON.parse(readFileSync(join(out, "runs.json"), "utf8"))[0];
check("the stand-in got the whole task", sent.length === script.length && run?.requests === script.length, `${sent.length} requests, ${all.length} characters`);
check("the window with the password was looked at", said.includes('edit \\\\\\"Password\\\\\\"') || said.includes('edit \\"Password\\"'));
for (const [i, f] of tries.entries()) {
  const [name] = f(""), r = results.find((r) => r.name === name);
  check(`password field: ${name} was refused`, r?.is_error, r?.result[0].text);
}
check("the password was never sent", !all.includes("fixture-secret"));
check("the text of the window not looked at was never sent", !all.includes("5512"));
check("no title of another window on this PC was sent", titles.length > 0 && !titles.some((t) => all.includes(JSON.stringify(t).slice(1, -1))), `${titles.length} titles`);
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
