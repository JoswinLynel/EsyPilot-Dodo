//! The connection test: two short requests that find out whether a model answers and can use a tool, the two things
//! EsyPilot needs from it. A model list says neither (Google's does not even say whether the account can pay).
use super::{Conversation, Error, Provider, Tool, ToolResult, Usage};
use serde_json::json;
use tokio::sync::watch;

/// Reasoning counts towards it, so it is far more than the answers need.
const MAX_OUTPUT: u32 = 8192;

/// How far the test got.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Answers,
    UsesTool,
}

/// `word` is new for every test, so that only a model that really used the tool can know it. Nothing of the person's is
/// sent. `step` hears of each step as it is reached and `used` of the tokens each reply cost. `Ok` whether or not the
/// model used the tool; `Err` when a request failed.
pub async fn probe(p: &Provider, model: &str, word: &str, mut step: impl FnMut(Step), mut used: impl FnMut(Usage), stop: watch::Receiver<bool>) -> Result<(), Error> {
    let tool = Tool {
        name: "look_up".into(),
        description: "Looks up an entry in a small word list and returns the word stored under it.".into(),
        schema: json!({"type": "object", "properties": {"entry": {"type": "string", "description": "The entry to look up"}}, "required": ["entry"]}),
    };
    let mut c = Conversation::new(p.service, model, "This is a connection test. Do exactly what is asked and nothing else.", vec![tool]);
    c.person("Use the look_up tool to look up the entry \"garden\". Then reply with only the word it returns.");
    let first = p.send(&c, MAX_OUTPUT, |_| {}, stop.clone()).await?;
    used(first.usage);
    step(Step::Answers);
    let right = |call: &super::ToolCall| call.name == "look_up" && call.args.as_ref().is_ok_and(|a| a["entry"] == "garden");
    if first.calls.is_empty() || !first.calls.iter().all(right) {
        return Ok(());
    }
    c.reply(&first);
    c.results(first.calls.iter().map(|call| ToolResult { call_id: call.id.clone(), name: call.name.clone(), content: word.into(), is_error: false }).collect());
    let second = p.send(&c, MAX_OUTPUT, |_| {}, stop).await?;
    used(second.usage);
    if second.calls.is_empty() && second.text.contains(word) {
        step(Step::UsesTool);
    }
    Ok(())
}
