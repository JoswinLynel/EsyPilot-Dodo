//! Finding a person's address by the name the owner said. The model never sees what is found here (D-066).
use super::account::Account;
use super::server::Reply;
use super::{visible, Fail, Problem};
use serde_json::{json, Value};

/// One address of one person.
#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    pub name: String,
    pub address: String,
}

#[derive(PartialEq, Debug)]
pub enum Found {
    /// Exactly one address belongs to exactly this name.
    One(Person),
    /// The person has to choose. Also when only a similar name was found, even if it is one.
    Several(Vec<Person>),
    Nobody,
}

/// An address EsyPilot writes to: plain letters only, so that none can look like another.
// shortcut: addresses with letters outside English are refused, until a customer needs one
pub fn valid(a: &str) -> bool {
    let Some((who, at)) = a.split_once('@') else { return false };
    let label = |l: &str| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    a.len() <= 254
        && (1..=64).contains(&who.len())
        && who.split('.').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&b)))
        && at.contains('.')
        && at.split('.').all(label)
}

pub fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Everybody in one reply, and whether every word that was asked for is a word of their name.
fn read(v: &Value, asked: &[String]) -> Vec<(bool, Person)> {
    let mut all: Vec<(bool, Person)> = Vec::new();
    for p in v["results"].as_array().into_iter().flatten() {
        let (name, address) = (p["name"].as_str().unwrap_or_default(), p["email"].as_str().unwrap_or_default().trim());
        let known = words(name);
        let sure = asked.iter().all(|w| known.contains(w));
        if valid(address) && !all.iter().any(|(_, q)| q.address.eq_ignore_ascii_case(address)) {
            let name = visible(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
            all.push((sure, Person { name, address: address.into() }));
        }
    }
    all
}

impl Account {
    /// Looks a name up among the saved contacts.
    // shortcut: Google gives one name and one address for each contact, so a second address or a nickname is not known,
    // until Google's server tells more
    pub async fn find(&self, name: &str) -> Result<Found, Problem> {
        if !self.token().await?.1 {
            return Err(Problem::NoContacts);
        }
        let asked = words(name);
        if asked.is_empty() {
            return Ok(Found::Nobody);
        }
        let warm = *self.warm.lock().unwrap();
        for last in [warm, true] {
            let mut all = match self.tool(&self.people, "search_contacts", json!({ "query": name.trim(), "maxResults": 30 }), None).await {
                Ok(Reply::Done(v)) => read(&v, &asked),
                Ok(Reply::Asks(_)) => return Err(Problem::Unexpected),
                Err(Fail { problem: Problem::NoPermission, .. }) => return Err(Problem::NoContacts),
                Err(f) => return Err(f.problem),
            };
            let any_sure = all.iter().any(|a| a.0);
            all.retain(|a| a.0 == any_sure);
            let mut all: Vec<Person> = all.into_iter().map(|a| a.1).collect();
            match all.len() {
                // Google may not have been ready for the first search ever; "nobody" is only believed the second time.
                0 if !last => tokio::time::sleep(self.google.settle).await,
                0 => break,
                n => {
                    *self.warm.lock().unwrap() = true;
                    return Ok(if n == 1 && any_sure { Found::One(all.remove(0)) } else { Found::Several(all) });
                }
            }
        }
        *self.warm.lock().unwrap() = true;
        Ok(Found::Nobody)
    }
}
