//! "Open Excel" and the like: done on this PC, without asking the model (Milestone 4 plan, section 5). Through the same
//! tools and rules as every task; anything that is not plainly one installed app goes to the model.
use super::*;
use crate::automation::apps::{self, App};
use serde_json::json;

pub struct Quick {
    app: Option<String>,
    turn: u8,
    model: Box<dyn Brain>,
}

impl Quick {
    pub fn new(request: &str, model: Box<dyn Brain>) -> Self {
        Quick { app: asked_for(request), turn: 0, model }
    }
}

/// The name in "open <name>", if that is all the request says.
fn asked_for(request: &str) -> Option<String> {
    let r = request.trim().trim_end_matches(['.', '!']).to_lowercase();
    let r = r.trim_start_matches("please ").trim_end_matches(" please").trim_end_matches(" app");
    let name = ["open ", "start ", "launch "].iter().find_map(|v| r.strip_prefix(v))?.trim();
    let name = name.strip_prefix("the ").unwrap_or(name);
    (!name.is_empty()).then(|| name.to_string())
}

/// The one app with this name, with or without its maker in front. Two of them, or only similar names, are not plain.
fn plainly<'a>(all: &'a [App], name: &str) -> Option<&'a str> {
    let is = |a: &&App| {
        let n = a.name.to_lowercase();
        a.from_start && ["", "microsoft ", "google "].iter().any(|maker| n.strip_prefix(maker) == Some(name))
    };
    let mut found = all.iter().filter(is);
    found.next().filter(|_| found.next().is_none()).map(|a| a.name.as_str())
}

impl Brain for Quick {
    fn next(&mut self, results: Vec<ToolResult>, stop: watch::Receiver<bool>) -> (Result<Answer, gateway::Error>, Usage) {
        if self.turn == 0 {
            // Its name as Windows writes it, or nothing.
            self.app = self.app.take().and_then(|n| plainly(&apps::installed().unwrap_or_default(), &n).map(String::from));
        }
        let Some(app) = &self.app else { return self.model.next(results, stop) };
        self.turn += 1;
        let last = results.last().map(|r| r.content.as_str()).unwrap_or_default();
        let (name, args) = match self.turn {
            1 => ("find_apps", json!({"name": app})),
            2 => match last.lines().find_map(|l| l.split_once(' ').filter(|(_, n)| n == app)) {
                Some((id, _)) => ("open_app", json!({"app": id})),
                None => ("finish", json!({"summary": last, "done": false})), // one EsyPilot never opens
            },
            _ if last.starts_with("Its window is") => ("finish", json!({"summary": format!("{app} is open.")})),
            _ => ("finish", json!({"summary": last.lines().next().unwrap_or_default(), "done": false})),
        };
        (Ok(Answer { text: String::new(), calls: vec![ToolCall { id: self.turn.to_string(), name: name.into(), args: Ok(args) }] }), Usage::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_request_for_one_app_skips_the_model() {
        let app = |name: &str| App { name: name.into(), id: name.into(), store: false, from_start: true };
        let all = [app("Excel"), app("Google Chrome"), app("Paint"), app("Paint 3D"), app("Notes"), app("Notes"), app("Invoice Maker")];
        let opens = |r: &str| asked_for(r).and_then(|n| plainly(&all, &n));
        for (request, want) in [("Open Excel", "Excel"), (" please open the excel app. ", "Excel"), ("Start Chrome", "Google Chrome"), ("launch Paint please", "Paint")] {
            assert_eq!(opens(request), Some(want), "{request}");
        }
        for request in ["Open Excel and add up my hours", "Open Notes", "Open the invoice", "Open", "Excel", "Reopen Excel", "Do not open Excel"] {
            assert_eq!(opens(request), None, "{request}");
        }
    }
}
