//! `--show-tasks <file>`: the panel with scripted tasks, to see and test every state of it for free (Milestone 4 plan,
//! step 6). The file has one entry for each request that can be typed. Nothing is sent to a provider and no app is used.
use super::*;
use crate::gateway::{Error, Kind};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;

pub static FILE: OnceLock<PathBuf> = OnceLock::new();

struct Script(VecDeque<Value>, u32);

impl Brain for Script {
    fn next(&mut self, _: Vec<ToolResult>, stop: watch::Receiver<bool>) -> (Result<Answer, Error>, Usage) {
        let turn = self.0.pop_front().unwrap_or_default();
        let until = Instant::now() + Duration::from_millis(turn["think_ms"].as_u64().unwrap_or(0));
        while Instant::now() < until {
            if *stop.borrow() {
                return (Err(Error::new(Kind::Stopped, "stopped")), Usage::default());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if let Ok(kind) = serde_json::from_value::<Kind>(turn["error"].clone()) {
            return (Err(Error::new(kind, "scripted")), Usage::default());
        }
        self.1 += 1;
        let calls = turn["calls"].as_array().into_iter().flatten().enumerate();
        let calls = calls.map(|(i, c)| ToolCall { id: format!("{}-{i}", self.1), name: c[0].as_str().unwrap_or_default().into(), args: Ok(c[1].clone()) }).collect();
        (Ok(Answer { text: "The scripted task is finished.".into(), calls }), Usage { input: 1000, output: 100, ..Usage::default() })
    }
}

/// Each call names its step, its app, the card it needs and how it ends.
#[derive(Default)]
struct Pretend {
    place: String,
    allowed: HashSet<String>,
    behind: bool,
}

impl Hands for Pretend {
    fn check(&mut self, call: &ToolCall) -> Check {
        let args = call.args.clone().unwrap_or_default();
        self.place = args["place"].as_str().unwrap_or_default().into();
        let what = args["what"].as_str().unwrap_or_default().to_string();
        match serde_json::from_value::<Card>(args["ask"].clone()) {
            Ok(card) if !self.allowed.contains(&card.title) => Check::Ask(Card { kept: if card.kept.is_empty() { what } else { card.kept.clone() }, ..card }),
            _ => Check::Go(what),
        }
    }

    fn allow(&mut self, call: &ToolCall, _: bool) {
        self.allowed.extend(call.args.as_ref().ok().and_then(|a| a["ask"]["title"].as_str()).map(String::from));
    }

    fn act(&mut self, call: &ToolCall, _: Option<&Card>, checking: &mut dyn FnMut()) -> Outcome {
        let args = call.args.clone().unwrap_or_default();
        std::thread::sleep(Duration::from_millis(args["ms"].as_u64().unwrap_or(0)));
        checking();
        match args["ends"].as_str().unwrap_or("done") {
            "failed" => Outcome::Failed { short: "Greyed out".into(), content: String::new() },
            "unclear" => Outcome::Unclear { content: String::new(), news: vec![] },
            "touched" => Outcome::Touched { short: "You used the keyboard or mouse".into() },
            "behind" if !std::mem::replace(&mut self.behind, true) => Outcome::Behind { app: self.place.clone() },
            _ => Outcome::Done { short: String::new(), content: String::new(), verified: Some(true) },
        }
    }

    fn place(&self) -> String {
        self.place.clone()
    }
}

/// Starts the scripted task with this request. `None`: the file has none, or a task is running.
pub fn start(db: Arc<Mutex<Connection>>, request: &str, heard: bool) -> Option<Arc<Control>> {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(FILE.get()?).ok()?).ok()?;
    let task = all.get(request.trim_end_matches('.'))?; // speech ends in a full stop
    let limits = Limits { steps: task["limit"].as_u64().map_or(LIMITS.steps, |n| n as u32), ..LIMITS };
    super::start(db, request, heard, Box::new(Script(task["turns"].as_array()?.clone().into(), 0)), Box::new(Pretend::default()), limits)
}
