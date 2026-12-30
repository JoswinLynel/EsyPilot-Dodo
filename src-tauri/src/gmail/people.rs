//! Finding a person's address by the name the owner said. The model never sees what is found here (D-066).
use super::account::Account;
use super::{visible, Problem};
use reqwest::{Method, Url};
use serde_json::Value;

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

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Everybody in one reply, and whether every word that was asked for is a word of their name.
fn read(v: &Value, asked: &[String]) -> Vec<(bool, Person)> {
    let mut all = Vec::new();
    for p in v["results"].as_array().into_iter().flatten().map(|r| &r["person"]) {
        let texts = |field: &str, of: &str| p[field].as_array().into_iter().flatten().filter_map(|n| n[of].as_str()).map(str::to_string).collect::<Vec<_>>();
        let (names, nicknames) = (texts("names", "displayName"), texts("nicknames", "value"));
        let known: Vec<String> = names.iter().chain(&nicknames).flat_map(|n| words(n)).collect();
        let sure = !asked.is_empty() && asked.iter().all(|w| known.contains(w));
        let name: String = visible(names.first().or(nicknames.first()).map_or("", |n| n)).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
        for address in texts("emailAddresses", "value").iter().map(|a| a.trim()).filter(|a| valid(a)) {
            all.push((sure, Person { name: name.clone(), address: address.into() }));
        }
    }
    all
}

impl Account {
    /// Looks a name up among the saved contacts and the people written to before.
    pub async fn find(&self, name: &str) -> Result<Found, Problem> {
        let rights = self.rights().await?;
        // People with the permission each list needs, and what may be asked of it.
        let lists = [(rights.contacts, "/v1/people:searchContacts", "names,nicknames,emailAddresses"), (rights.others, "/v1/otherContacts:search", "names,emailAddresses")];
        let lists: Vec<_> = lists.into_iter().filter(|l| l.0).collect();
        if lists.is_empty() {
            return Err(Problem::NoContacts);
        }
        let asked = words(name);
        if asked.is_empty() {
            return Ok(Found::Nobody);
        }
        let first = !*self.warm.lock().unwrap();
        if first {
            for (_, path, fields) in &lists {
                self.search(path, fields, "").await?;
            }
            *self.warm.lock().unwrap() = true;
        }
        for again in [first, false] {
            let mut all: Vec<(bool, Person)> = Vec::new();
            for (_, path, fields) in &lists {
                for (sure, p) in read(&self.search(path, fields, name.trim()).await?, &asked) {
                    if !all.iter().any(|(s, q)| (*s || !sure) && q.address.eq_ignore_ascii_case(&p.address)) {
                        all.retain(|(_, q)| !q.address.eq_ignore_ascii_case(&p.address));
                        all.push((sure, p));
                    }
                }
            }
            let any_sure = all.iter().any(|a| a.0);
            all.retain(|a| a.0 == any_sure);
            let mut all: Vec<Person> = all.into_iter().map(|a| a.1).collect();
            match all.len() {
                // Google may not have been ready for the first search ever; "nobody" is only believed the second time.
                0 if again => tokio::time::sleep(self.google.settle).await,
                0 => break,
                1 if any_sure => return Ok(Found::One(all.remove(0))),
                _ => return Ok(Found::Several(all)),
            }
        }
        Ok(Found::Nobody)
    }

    async fn search(&self, path: &str, fields: &str, query: &str) -> Result<Value, Problem> {
        let q = Url::parse_with_params("http://q", [("query", query), ("readMask", fields), ("pageSize", "30")]).ok().and_then(|u| u.query().map(str::to_string)).ok_or(Problem::Unexpected)?;
        Ok(self.call("contacts", &self.people, Method::GET, &format!("{path}?{q}"), "", vec![]).await?)
    }
}
