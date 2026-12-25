//! `esypilot --record-provider gemini <model> <empty folder>`: records real replies for the tests (Milestone 3 plan,
//! section 7). The person starts it: it uses their saved key and costs them 11 short requests with invented content. It
//! saves reply bodies and timings, never headers or our requests, and nothing at all if the key is in any of them. Then
//! it searches EsyPilot's own files for the key and prints only whether it was found.
//!
//! `esypilot --check-models gemini`: the connection test on every model the account lists, one line each. Two short
//! requests per model.
//!
//! `esypilot --find-key`: only the search for the key. It must be started outside the Claude app, which shows the
//! programs it starts a private copy of the person's folders.
use super::http::Tap;
use super::keys::{self, Secret};
use super::{check, gemini, Conversation, Kind, Model, Provider, Reply, Service, Tool, ToolResult};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::watch;
use zeroize::Zeroizing;

/// The most a reply may cost. Reasoning counts towards it.
const MAX_OUTPUT: u32 = 1000;

pub struct Recording {
    /// File name; a reply refused with a status has it in its name.
    pub file: String,
    pub body: Vec<u8>,
    /// How the adapter read it, times in ms and tokens.
    pub about: serde_json::Value,
}

pub fn run(args: &[String], address: &str, places: &[PathBuf]) -> i32 {
    end(go(args, address, places))
}

pub fn run_models(args: &[String], address: &str) -> i32 {
    end(go_models(args, address))
}

pub fn run_find(address: &str, places: &[PathBuf]) -> i32 {
    end(go_find(address, places))
}

fn end(r: Result<(), String>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            println!("{e}"); // a release build has no console: started with "| Out-Host", this is all PowerShell shows
            1
        }
    }
}

fn load(address: &str) -> Result<Secret, String> {
    keys::load(Service::Gemini.id(), address).map_err(|e| format!("Windows could not read the key ({}).", e.code()))?.ok_or("No Gemini key is saved in EsyPilot.".into())
}

/// With the account's models, which cost nothing to ask for.
fn connect(address: &str, used: impl Fn(&str, super::Usage) + Send + Sync + 'static) -> Result<(Provider, Vec<Model>), String> {
    let p = Provider::new(Service::Gemini, address, load(address)?, used).map_err(|e| e.to_string())?;
    let (_keep, stop) = watch::channel(false);
    let models = tauri::async_runtime::block_on(p.models(stop)).map_err(|e| e.to_string())?;
    Ok((p, models))
}

fn go_models(args: &[String], address: &str) -> Result<(), String> {
    if args != [Service::Gemini.id()] {
        return Err("Usage: esypilot --check-models gemini".into());
    }
    let total = Arc::new(Mutex::new((0, 0)));
    let sum = total.clone();
    let (p, models) = connect(address, move |_, u| {
        let mut t = sum.lock().unwrap();
        *t = (t.0 + u.input, t.1 + u.output);
    })?;
    let (_keep, stop) = watch::channel(false);
    let word = format!("fern-{}", std::process::id());
    let mut works = 0;
    for m in &models {
        let mut tool = false;
        let r = tauri::async_runtime::block_on(check::probe(&p, &m.id, &word, |s| tool |= s == check::Step::UsesTool, stop.clone()));
        let (sent, received) = std::mem::take(&mut *total.lock().unwrap());
        let says = match &r {
            Ok(()) if tool => "works".into(),
            Ok(()) => "answers, but did not use the tool".into(),
            Err(e) => format!("FAILED: {e} ({})", e.detail),
        };
        works += usize::from(tool);
        println!("{}: {says}, {sent} tokens sent, {received} received", m.id);
        if r.is_err_and(|e| matches!(e.kind, Kind::Key | Kind::NoCredit)) {
            break; // the same for every model
        }
    }
    println!("{works} of {} models work with EsyPilot", models.len());
    if works == models.len() { Ok(()) } else { Err("Not every model passed.".into()) }
}

fn go(args: &[String], address: &str, places: &[PathBuf]) -> Result<(), String> {
    let [service, model, dir] = args else { return Err("Usage: esypilot --record-provider gemini <model> <empty folder>".into()) };
    if service != Service::Gemini.id() {
        return Err("Only gemini can be recorded.".into());
    }
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("The folder could not be made: {e}"))?;
    if std::fs::read_dir(dir).map_err(|e| e.to_string())?.next().is_some() {
        return Err("The folder is not empty.".into());
    }
    let key = load(address)?;
    let (p, models) = connect(address, |_, _| {})?;
    if !models.iter().any(|m| m.id == *model) {
        return Err(format!("Your account does not list {model}. It lists: {}", models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let refused = Provider::new(Service::Gemini, address, Secret::new("INVENTED-key-for-a-recording".into()).expect("a valid shape"), |_, _| {}).map_err(|e| e.to_string())?;
    let all = tauri::async_runtime::block_on(record(p, refused, model));
    save(dir, &all, &key)?;
    println!("Saved {} replies in {}", all.len(), dir.display());
    say_where(places, &key)
}

/// Free, and nothing is sent.
fn go_find(address: &str, places: &[PathBuf]) -> Result<(), String> {
    say_where(places, &load(address)?)
}

fn say_where(places: &[PathBuf], key: &Secret) -> Result<(), String> {
    let (files, unread, found) = search(places, key);
    places.iter().for_each(|p| println!("Searching {}", p.display()));
    println!("Your key in EsyPilot's own files: {} ({files} files searched, {unread} could not be read)", if found.is_empty() { "not found" } else { "FOUND" });
    found.iter().for_each(|f| println!("  {}", f.display()));
    if found.is_empty() { Ok(()) } else { Err("Tell Claude about this. Do not share these files.".into()) }
}

/// Eleven requests at most: nothing is tried again.
pub async fn record(mut p: Provider, mut refused: Provider, model: &str) -> Vec<Recording> {
    let tap = Tap::default();
    p.http.tap = Some(tap.clone());
    refused.http.tap = Some(tap.clone());
    let mut all = Vec::new();
    let new = |system: &str, words: &str| {
        let tool = Tool {
            name: "look_up".into(),
            description: "Looks up one entry in a small word list and returns the word stored under it.".into(),
            schema: json!({"type": "object", "properties": {"entry": {"type": "string", "description": "The entry to look up"}}, "required": ["entry"]}),
        };
        let mut c = Conversation::new(Service::Gemini, model, system, vec![tool]);
        c.person(words);
        c
    };
    let brief = "This is a test. Do exactly what is asked and nothing else.";

    ask(&p, &tap, &new(brief, "Write one sentence about moss."), MAX_OUTPUT, "text", &mut all).await;
    for (name, words) in [
        ("one-tool", "Use the look_up tool to look up the entry \"garden\". Then reply with only the word it returns."),
        ("two-tools", "Look up the entries \"garden\" and \"river\" with the look_up tool, both calls at once in the same reply. Then reply with only the two words."),
    ] {
        let mut c = new(brief, words);
        let Some(r) = ask(&p, &tap, &c, MAX_OUTPUT, name, &mut all).await else { continue };
        if r.calls.is_empty() {
            continue; // the summary shows it
        }
        c.reply(&r);
        let word = |call: &super::ToolCall| if call.args.as_ref().is_ok_and(|a| a["entry"] == "river") { "pebble-17" } else { "fern-42" };
        c.results(r.calls.iter().map(|x| ToolResult { call_id: x.id.clone(), name: x.name.clone(), content: word(x).into(), is_error: false }).collect());
        ask(&p, &tap, &c, MAX_OUTPUT, &format!("{name}-answer"), &mut all).await;
    }
    ask(&p, &tap, &new(brief, "Write a story of 500 words about moss."), 40, "too-long", &mut all).await;
    ask(&refused, &tap, &new(brief, "Hello"), MAX_OUTPUT, "refused-key", &mut all).await;
    ask(&p, &tap, &new(brief, "Six people sit at a round table. Ann is not beside Ben, Cy is opposite Di, and Ed is two seats from Flo. How many seatings are there, counting rotations once?"), MAX_OUTPUT, "reasoning", &mut all).await;
    // One long conversation, as a task will be: Google caches from 4,096 tokens on, and models before Gemini 4 only what
    // a request repeats from a whole earlier one.
    let list: String = (1..=300).map(|i| format!("Entry {i}: shelf {}, row {}, {} grams of moss.\n", i % 7 + 1, i % 23 + 1, i * 37 % 900)).collect();
    let on_shelf = |entry: u32| format!("On which shelf is entry {entry}? Reply with the number only.");
    let mut c = new(&format!("{brief} Answer from this list.\n{list}"), &on_shelf(12));
    for (i, next) in [140, 288, 0].into_iter().enumerate() {
        let Some(r) = ask(&p, &tap, &c, MAX_OUTPUT, &format!("long-{}", i + 1), &mut all).await else { break };
        c.reply(&r);
        c.person(&on_shelf(next)); // the last one is never sent
    }
    all
}

/// One request through the adapter itself, without `Provider::send` and its second and third tries.
async fn ask(p: &Provider, tap: &Tap, c: &Conversation, max_output: u32, name: &str, all: &mut Vec<Recording>) -> Option<Reply> {
    tap.lock().unwrap().clear();
    let start = Instant::now();
    let result = gemini::send(&p.http, &p.key, c, max_output, &mut |_| {}, &mut None).await;
    let pieces = std::mem::take(&mut *tap.lock().unwrap());
    let ms = |a: Instant, b: Instant| (b - a).as_millis() as u64;
    let first = pieces.first().map(|x| ms(start, x.0));
    let pause = pieces.windows(2).map(|w| ms(w[0].0, w[1].0)).max();
    let (outcome, tokens, status) = match &result {
        Ok(r) => (format!("{} characters, {} tool calls", r.text.chars().count(), r.calls.len()), json!({"sent": r.usage.input, "received": r.usage.output, "cached": r.usage.cache_read}), None),
        Err(e) => (format!("{:?} ({})", e.kind, e.detail), json!(null), e.detail.split(' ').next().and_then(|s| s.parse::<u16>().ok())),
    };
    println!("{name}: {outcome}, first piece after {} ms, longest pause {} ms, tokens {tokens}", first.unwrap_or(0), pause.unwrap_or(0));
    all.push(Recording {
        file: status.map_or(format!("{name}.sse"), |s| format!("{name}.{s}.json")),
        body: pieces.into_iter().flat_map(|x| x.1).collect(),
        about: json!({"model": c.model, "outcome": outcome, "first_ms": first, "longest_pause_ms": pause, "tokens": tokens}),
    });
    result.ok()
}

/// Writes every reply, or none if the key is in any of them.
pub fn save(dir: &Path, all: &[Recording], key: &Secret) -> Result<(), String> {
    let forms = forms(key);
    if all.iter().any(|r| holds(&r.body, &forms) || holds(r.about.to_string().as_bytes(), &forms)) {
        return Err("A reply contains the key, so nothing was saved.".into());
    }
    let about: serde_json::Map<_, _> = all.iter().map(|r| (r.file.clone(), r.about.clone())).collect();
    let summary = serde_json::to_vec_pretty(&about).expect("plain data serialises");
    let mut files = all.iter().map(|r| (r.file.as_str(), &r.body)).chain([("summary.json", &summary)]);
    files.try_for_each(|(name, body)| std::fs::write(dir.join(name), body)).map_err(|e| format!("The replies could not be saved: {e}"))
}

/// Files read, files that could not be read, and those that hold the key.
pub fn search(places: &[PathBuf], key: &Secret) -> (usize, usize, Vec<PathBuf>) {
    let forms = forms(key);
    let (mut files, mut unread, mut found, mut left) = (0, 0, Vec::new(), places.to_vec());
    while let Some(dir) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            unread += 1;
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                left.push(path);
                continue;
            }
            match std::fs::read(&path) {
                Ok(b) => {
                    files += 1;
                    if holds(&b, &forms) {
                        found.push(path);
                    }
                }
                Err(_) => unread += 1,
            }
        }
    }
    (files, unread, found)
}

type Forms = Vec<Zeroizing<Vec<u8>>>;

/// The key as it could be written somewhere: plain, URL-encoded or Base64 (at each of its three offsets), each in UTF-8
/// and UTF-16.
fn forms(key: &Secret) -> Forms {
    let key = key.expose().as_bytes();
    let url = key.iter().flat_map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(b) { vec![*b] } else { format!("%{b:02X}").into_bytes() }).collect();
    let mut all: Forms = vec![Zeroizing::new(key.to_vec()), Zeroizing::new(url)];
    all.extend((0..3).map(|before| Zeroizing::new(base64_inside(key, before))));
    all.retain(|f| !f.is_empty()); // a very short key has no Base64 of its own
    let wide: Forms = all.iter().map(|f| Zeroizing::new(f.iter().flat_map(|b| [*b, 0]).collect())).collect();
    all.extend(wide);
    all
}

/// The Base64 characters that `key` alone decides when `before` bytes (0 to 2) stand in front of it.
fn base64_inside(key: &[u8], before: usize) -> Vec<u8> {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    key[(3 - before) % 3..].chunks_exact(3).flat_map(|c| [c[0] >> 2, (c[0] & 3) << 4 | c[1] >> 4, (c[1] & 15) << 2 | c[2] >> 6, c[2] & 63].map(|i| SET[i as usize])).collect()
}

fn holds(text: &[u8], forms: &Forms) -> bool {
    forms.iter().any(|f| text.windows(f.len()).any(|w| w == f.as_slice()))
}
