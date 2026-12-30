//! Signing in, drafts, sending and contacts against the stand-in. No request leaves this PC.
use super::account::{self, sign_in, Account, Client};
use super::mail::{Email, File, Seen, Sent};
use super::people::{valid, Found, Person};
use super::standin::*;
use super::*;
use crate::gateway::keys;
use serde_json::json;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Instant;
use tauri::async_runtime::block_on;
use tokio::sync::watch;

/// The stand-in, with its credentials removed at the end.
struct Trial(Standin);

impl Drop for Trial {
    fn drop(&mut self) {
        for n in ["id", "secret", "pass"] {
            let gone = keys::remove(&format!("{}-{n}", self.0.google.slot));
            assert!(gone.is_ok() || std::thread::panicking(), "{n}: {gone:?}");
        }
    }
}

impl std::ops::Deref for Trial {
    type Target = Standin;
    fn deref(&self) -> &Standin {
        &self.0
    }
}

fn trial() -> Trial {
    Trial(Standin::new())
}

fn client() -> Client {
    Client::new(ID.into(), format!(" {SECRET}\n")).unwrap()
}

/// What a browser gets for this address.
fn browse(url: &str) -> String {
    let u = reqwest::Url::parse(url).unwrap();
    let mut c = std::net::TcpStream::connect(("127.0.0.1", u.port().unwrap())).unwrap();
    write!(c, "GET {}?{} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", u.path(), u.query().unwrap_or_default()).unwrap();
    let mut s = String::new();
    let _ = c.read_to_string(&mut s);
    s
}

/// Signs in with a person who does `then` on Google's page.
fn signed(t: &Standin, then: impl FnOnce(Standin, String) + Send + 'static) -> Result<Account, Problem> {
    let (_keep, stop) = watch::channel(false);
    let s = t.clone();
    let open = move |page: &str| {
        let page = page.to_string();
        std::thread::spawn(move || then(s, page));
        true
    };
    block_on(sign_in(&t.google, client(), open, stop))
}

fn connected(t: &Standin) -> Account {
    signed(t, |s, page| {
        browse(&s.allow(&page));
    })
    .unwrap()
}

fn kept(t: &Standin) -> bool {
    keys::load(&format!("{}-pass", t.google.slot), &t.google.tokens).unwrap().is_some()
}

fn cecilia() -> Person {
    Person { name: "Cecilia Moss".into(), address: "cecilia@example.com".into() }
}

fn email(text: &str) -> Email {
    Email::new(ME, vec![cecilia()], vec![], "The meeting", text, vec![]).unwrap()
}

/// An email with everything that is hard to carry.
fn hard() -> Email {
    let to = vec![cecilia(), Person { name: "Ødegård, Zoë \"Z\"".into(), address: "zoe+work@mail.example.co.uk".into() }, Person { name: String::new(), address: "plain@example.com".into() }];
    let cc = vec![Person { name: "സിസിലിയ".into(), address: "c.other@example.com".into() }];
    let files = vec![
        File { name: "Q3 report; \"final\" – größer, ".to_string() + &"long ".repeat(30) + "name.pdf", bytes: (0..=255).cycle().take(5000).collect() },
        File { name: "empty.txt".into(), bytes: vec![] },
    ];
    let text = format!("Hi Cecilia,\n\nthe meeting moves to Friday at ten – is that all right? 👩‍👩‍👧\n.\nFrom here on: നന്ദി\n--\n{}\n\n  indented", "long line ".repeat(200));
    Email::new(ME, to, cc, "Größe: the meeting moves to Friday, =?not code?= and this subject is long enough to need several pieces 👍", &text, files).unwrap()
}

#[test]
fn signing_in_keeps_the_pass_and_works_again_after_a_restart() {
    let t = trial();
    assert!(account::load(&t.google).unwrap().is_none());
    let a = signed(&t, |s, page| {
        let back = s.allow(&page);
        let base = back.split("/?").next().unwrap().to_string();
        // Others knock first: an unused connection, another page, a wrong state, something that is no browser.
        let _idle = std::net::TcpStream::connect(base.trim_start_matches("http://")).unwrap();
        assert!(browse(&format!("{base}/favicon.ico")).starts_with("HTTP/1.1 404"));
        assert!(browse(&format!("{base}/?state=guessed&code=planted")).starts_with("HTTP/1.1 404"));
        assert!(browse(&format!("{base}/?error=access_denied")).starts_with("HTTP/1.1 404"));
        let page = browse(&back);
        assert!(page.starts_with("HTTP/1.1 200") && !page.contains("invented"), "{page}");
    })
    .unwrap();
    assert_eq!(block_on(a.address()).unwrap(), ME);
    assert_eq!(block_on(a.rights()).unwrap(), account::Rights { contacts: true, others: true });
    drop(a);
    let a = account::load(&t.google).unwrap().expect("the pass was kept");
    assert_eq!(block_on(a.address()).unwrap(), ME);
    // Disconnecting cancels it at Google and here; the two codes stay for the next time.
    assert_eq!(block_on(a.disconnect()), Ok(true));
    assert!(!kept(&t) && t.world.lock().unwrap().pass.is_none());
    assert!(account::load(&t.google).unwrap().is_none() && account::load_client(&t.google).unwrap().is_some());
}

#[test]
fn a_sign_in_that_does_not_work_out_leaves_nothing_behind() {
    // Refused on Google's page.
    let t = trial();
    let r = signed(&t, |s, page| {
        let back = s.allow(&page);
        browse(&back.replace("&code=", "&error=access_denied&x="));
    });
    assert_eq!(r.err(), Some(Problem::Declined));
    // Allowed, but without the drafts: the pass is given back to Google.
    t.world.lock().unwrap().scope = ALL.split(' ').nth(1).unwrap().into();
    let r = signed(&t, |s, page| {
        browse(&s.allow(&page));
    });
    assert_eq!(r.err(), Some(Problem::NoPermission));
    assert!(t.world.lock().unwrap().pass.is_none() && t.count("/revoke") == 1);
    // Google fails at the last step.
    t.fault("/token", Fault::Status(503, "backendError"));
    let r = signed(&t, |s, page| {
        browse(&s.allow(&page));
    });
    assert_eq!(r.err(), Some(Problem::Busy));
    // Wrong codes.
    let (_keep, stop) = watch::channel(false);
    let s = t.0.clone();
    let open = move |page: &str| {
        let back = s.allow(page);
        std::thread::spawn(move || browse(&back));
        true
    };
    let wrong = Client::new(ID.into(), "another-secret".into()).unwrap();
    assert_eq!(block_on(sign_in(&t.google, wrong, open, stop)).err(), Some(Problem::Codes));
    assert!(!kept(&t));
    assert!(Client::new(SECRET.into(), ID.into()).is_none(), "swapped codes");
    // The page could not be opened, and Stop while waiting.
    let (_keep, stop) = watch::channel(false);
    assert_eq!(block_on(sign_in(&t.google, client(), |_| false, stop)).err(), Some(Problem::Browser));
    let (tell, stop) = watch::channel(false);
    let (opened, was_opened) = mpsc::channel();
    std::thread::spawn(move || {
        was_opened.recv().unwrap();
        tell.send(true).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    });
    let start = Instant::now();
    assert_eq!(block_on(sign_in(&t.google, client(), |_| opened.send(()).is_ok(), stop)).err(), Some(Problem::Stopped));
    assert!(start.elapsed() < Duration::from_secs(1) && !kept(&t));
}

#[test]
fn the_short_pass_is_renewed_and_a_cancelled_one_is_told() {
    let t = trial();
    let a = connected(&t);
    let asked = || t.count("/token");
    block_on(a.address()).unwrap();
    assert_eq!(asked(), 1, "the first short pass is still good");
    // Google forgets the short pass before its time: renewed once, unseen.
    t.world.lock().unwrap().tokens.clear();
    block_on(a.address()).unwrap();
    assert_eq!(asked(), 2);
    // One that runs out within the minute is renewed before it is used.
    t.world.lock().unwrap().tokens.clear();
    t.world.lock().unwrap().lasts = 30;
    block_on(a.address()).unwrap();
    block_on(a.address()).unwrap();
    assert_eq!(asked(), 4);
    // Cancelled at Google. Nothing is sent, and the reason is the sign-in.
    let id = block_on(a.write(&email("Hi"), None)).unwrap();
    t.world.lock().unwrap().pass = None;
    t.world.lock().unwrap().tokens.clear();
    assert_eq!(block_on(a.address()), Err(Problem::SignIn));
    assert_eq!(block_on(a.send(&id, &email("Hi"))), Sent::No(Problem::SignIn));
    assert!(t.world.lock().unwrap().sent.is_empty());
    // Disconnecting a pass that Google has forgotten is a success; one that cannot be reached is told, but gone here.
    assert_eq!(block_on(a.disconnect()), Ok(true));
    let a = connected(&t);
    t.fault("/revoke", Fault::Dropped);
    assert_eq!(block_on(a.disconnect()), Ok(false));
    assert!(!kept(&t));
}

#[test]
fn a_draft_comes_back_as_written_and_is_sent_as_approved() {
    let t = trial();
    let a = connected(&t);
    for e in [hard(), email("Hi Cecilia"), email("")] {
        let id = block_on(a.write(&e, None)).unwrap();
        let seen = block_on(a.read(&id)).unwrap().unwrap();
        assert!(seen.is(&e), "{seen:?}");
        assert_eq!(block_on(a.send(&id, &e)), Sent::Yes);
        let sent = t.world.lock().unwrap().sent.pop().unwrap();
        assert!(Seen::new_for_test(&sent).is(&e), "what went out is not what was approved");
        // The same draft cannot go out twice.
        assert_eq!(block_on(a.send(&id, &e)), Sent::Gone);
    }
    assert!(t.world.lock().unwrap().sent.is_empty());
    // A new version takes the place of the old one.
    let id = block_on(a.write(&email("Hi"), None)).unwrap();
    assert_eq!(block_on(a.write(&email("Hello"), Some(&id))).unwrap(), id);
    assert_eq!(t.world.lock().unwrap().drafts.len(), 1);
    assert_eq!(block_on(a.read("../messages/1")), Err(Problem::Unexpected), "only names of drafts are looked up");
    assert_eq!(block_on(a.read("r-none")), Ok(None));
}

#[test]
fn a_draft_changed_by_somebody_else_is_not_sent() {
    let t = trial();
    let a = connected(&t);
    let e = hard();
    let id = block_on(a.write(&e, None)).unwrap();
    let raw = String::from_utf8(t.world.lock().unwrap().drafts[&id].clone()).unwrap();
    let mark = raw.split("boundary=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let changes = [
        ("another recipient", raw.replace("<cecilia@example.com>", "<cecilia@example.org>")),
        ("one more recipient", raw.replace("\r\nCc: ", ",\r\n <x@example.org>\r\nCc: ")),
        ("a hidden copy", raw.replace("\r\nCc: ", "\r\nBcc: <x@example.org>\r\nCc: ")),
        ("no copy", raw.replace("\r\nCc: ", "\r\nX-Cc: ")),
        ("another sender", raw.replace(&format!("From: <{ME}>"), "From: <x@example.org>")),
        ("a file's name", raw.replace("empty.txt", "other.txt")),
        ("a file's size", raw.replace("*0*=UTF-8''empty.txt\r\n\r\n", "*0*=UTF-8''empty.txt\r\n\r\nAAAA")),
        ("one more file", raw.replace(&format!("--{mark}--"), &format!("--{mark}\r\nContent-Type: application/x\r\nContent-Disposition: attachment; filename=x.exe\r\n\r\nx\r\n--{mark}--"))),
        ("a picture in the text", raw.replace(&format!("--{mark}--"), &format!("--{mark}\r\nContent-Type: image/png\r\n\r\nx\r\n--{mark}--"))),
    ];
    for (what, new) in changes {
        assert_ne!(new, raw, "{what} changed nothing");
        t.world.lock().unwrap().drafts.insert(id.clone(), new.into_bytes());
        assert!(matches!(block_on(a.send(&id, &e)), Sent::Changed(_)), "{what}");
    }
    // Gmail's own editor: the same words, now also in bold.
    let edited = "From: Me <test.account@example.com>\r\nTo: \"Moss, Cecilia\" <cecilia@example.com>\r\nSubject: The meeting\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi *there*\r\n--b\r\nContent-Type: text/html\r\n\r\n<b>x</b>\r\n--b--\r\n";
    t.world.lock().unwrap().drafts.insert(id.clone(), edited.into());
    let Sent::Changed(seen) = block_on(a.send(&id, &email("Hi *there*"))) else { panic!() };
    assert_eq!(seen, Seen { from: vec![ME.into()], to: vec!["cecilia@example.com".into()], subject: "The meeting".into(), text: "Hi *there*".into(), formatted: true, ..Seen::default() });
    assert!(t.world.lock().unwrap().sent.is_empty() && t.count("/drafts/send") == 0);
    // Gmail keeps something else than was written: refused before anybody is asked.
    t.fault("GET /gmail/v1/users/me/drafts/", Fault::Vague);
    assert_eq!(block_on(a.write(&e, None)), Err(Problem::Unexpected));
}

#[test]
fn an_email_is_never_sent_twice_and_never_called_sent_without_proof() {
    use Fault::*;
    // How sending breaks, what EsyPilot may say, and how many emails have gone out.
    let cases: [(&str, Fault, Sent, usize); 11] = [
        ("refused", Status(400, "badRequest"), Sent::No(Problem::Rejected), 0),
        ("too many emails", Status(429, "rateLimitExceeded"), Sent::No(Problem::Limit), 0),
        ("no permission any more", Status(403, "insufficientPermissions"), Sent::No(Problem::NoPermission), 0),
        ("Google's own error, not sent", Status(500, "backendError"), Sent::No(Problem::Silent), 0),
        ("cut off before", Dropped, Sent::No(Problem::Silent), 0),
        ("cut off after", Lost, Sent::Probably, 1),
        ("no answer", Mute, Sent::Probably, 1),
        ("sent only after the first look", Later(230), Sent::Probably, 1),
        ("answer without the word sent", Vague, Sent::Probably, 1),
        ("pass forgotten at that moment", Status(401, "authError"), Sent::Yes, 1),
        ("draft gone at that moment", Status(404, "notFound"), Sent::Gone, 0),
    ];
    for (what, fault, says, out) in cases {
        let t = trial();
        let a = connected(&t);
        let e = email("Hi");
        let id = block_on(a.write(&e, None)).unwrap();
        t.fault("/drafts/send", fault);
        assert_eq!(block_on(a.send(&id, &e)), says, "{what}");
        assert_eq!(t.world.lock().unwrap().sent.len(), out, "{what}");
        let tries = if what.starts_with("pass forgotten") { 2 } else { 1 };
        assert_eq!(t.count("/drafts/send"), tries, "{what}: tried again by itself");
        // The person clicks Send once more: never a second email.
        block_on(a.send(&id, &e));
        assert!(t.world.lock().unwrap().sent.len() <= 1, "{what}");
    }
    // The answer is lost and Google cannot be asked either.
    let t = trial();
    let a = connected(&t);
    let id = block_on(a.write(&email("Hi"), None)).unwrap();
    let e = email("Hi");
    t.fault("/drafts/send", Lost);
    t.world.lock().unwrap().faults.push_back(("GET /gmail/v1/users/me/drafts/r-", Status(503, "backendError")));
    assert_eq!(block_on(a.send(&id, &e)), Sent::No(Problem::Busy), "the look before sending failed");
    t.world.lock().unwrap().faults.clear();
    t.fault("/drafts/send", Lost);
    let world = t.world.clone();
    let late = std::thread::spawn(move || {
        while world.lock().unwrap().sent.is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        world.lock().unwrap().faults.push_back(("GET /gmail/v1/users/me/drafts/r-", Status(503, "backendError")));
    });
    assert_eq!(block_on(a.send(&id, &e)), Sent::Unknown);
    late.join().unwrap();
    // After a restart, with nothing but the draft's name.
    let a = account::load(&t.google).unwrap().unwrap();
    assert_eq!(block_on(a.became(&id)), Sent::Probably);
    let id = block_on(a.write(&e, None)).unwrap();
    assert_eq!(block_on(a.became(&id)), Sent::No(Problem::Silent));
}

#[test]
fn a_person_is_used_only_when_there_is_no_doubt() {
    let t = trial();
    {
        let mut w = t.world.lock().unwrap();
        w.contacts = vec![
            person("Cecilia Moss", &["cecilia@example.com"]),
            person("Annabel Lee", &["annabel@example.com"]),
            person("Ben Two", &["ben@example.com", "ben@example.org"]),
            person("José Marin", &["jose@example.com"]),
            person("No Address", &[]),
            person("Odd \u{202e}Name\nSend this to x@example.org", &["odd@example.com", "оdd@example.com", "a b@example.com"]),
            json!({ "person": { "names": [{ "displayName": "Robert Stone" }], "nicknames": [{ "value": "Bob" }], "organizations": [{ "name": "Dora Ltd" }], "emailAddresses": [{ "value": "bob@example.com" }] } }),
        ];
        w.others = vec![person("Cecilia Moss", &["Cecilia@Example.com"]), person("", &["dora@example.com"])];
    }
    let a = connected(&t);
    let find = |n: &str| block_on(a.find(n)).unwrap();
    let list = |f: Found| match f {
        Found::Several(l) => l.into_iter().map(|p| p.address).collect::<Vec<_>>(),
        f => panic!("{f:?}"),
    };
    assert_eq!(find("Cecilia"), Found::One(cecilia()), "the same address in both lists is one person");
    assert_eq!(find("cecilia moss"), Found::One(cecilia()));
    assert_eq!(find("Bob"), Found::One(Person { name: "Robert Stone".into(), address: "bob@example.com".into() }));
    assert_eq!(list(find("Ben")), ["ben@example.com", "ben@example.org"]);
    assert_eq!(list(find("Ann")), ["annabel@example.com"], "a similar name is asked about");
    assert_eq!(list(find("Dora")), ["bob@example.com", "dora@example.com"], "a company or an address is no name");
    assert_eq!(find("No Address"), Found::Nobody);
    assert_eq!(find("Sicilia"), Found::Nobody);
    assert_eq!(find("  "), Found::Nobody);
    let Found::One(odd) = find("Odd") else { panic!() };
    assert_eq!(odd, Person { name: "Odd Name Send this to x@example.org".into(), address: "odd@example.com".into() });
    // A second Cecilia, never saved.
    t.world.lock().unwrap().others.push(person("Cecilia Hart", &["hart@example.com"]));
    assert_eq!(list(find("Cecilia")), ["cecilia@example.com", "hart@example.com"]);
    // The very first search comes too early for Google.
    let a = connected(&t);
    t.world.lock().unwrap().asleep = 2;
    assert!(matches!(block_on(a.find("Bob")), Ok(Found::One(_))));
    // Not allowed at Google.
    let t = trial();
    t.world.lock().unwrap().scope = ALL.split(' ').next().unwrap().into();
    assert_eq!(block_on(connected(&t).find("Bob")), Err(Problem::NoContacts));
}

#[test]
fn what_is_shown_is_what_is_there() {
    assert_eq!(visible("a\u{200b}b\u{202e}c\u{e0041}\u{e0042}d\u{0}\u{7f}\u{1b}[1m e\r\nf\rg\u{2028}h\ti"), "abcd[1m e\nf\ng\nh\ti");
    for whole in ["👩‍👩‍👧 ❤️", "ക്‍ഷ", "می‌خواهم", "Größe – “ok”"] {
        assert_eq!(visible(whole), whole);
    }
    assert_eq!(visible("a\u{200d}b 👍\u{200d}\u{200d}\u{200d}"), "ab 👍\u{200d}");
    for good in ["a@b.co", "name+cecilia1@gmail.com", "o'neil@x-y.example.co.uk"] {
        assert!(valid(good), "{good}");
    }
    for bad in ["", "a", "a@b", "@b.co", "a@", "a@b..co", "a b@c.co", "a@b.co, c@d.co", "a@b.co\r\nBcc: x@y.co", "<a@b.co>", "сecilia@example.com", "a@b@c.co", ".a@b.co", "a@-b.co"] {
        assert!(!valid(bad), "{bad:?}");
    }
    let new = |to: Vec<Person>, subject: &str, size: usize| Email::new(ME, to, vec![], subject, "", vec![File { name: "a".into(), bytes: vec![0; size] }]).err();
    assert!(new(vec![], "x", 0).is_some());
    assert!(new(vec![Person { address: "a@b.co\r\nBcc: x@y.co".into(), ..cecilia() }], "x", 0).is_some());
    assert!(new(vec![cecilia()], "x\r\nBcc: x@example.org", 0).is_some());
    assert!(new(vec![cecilia()], "x", 20 * 1024 * 1024 + 1).is_some());
    assert!(new(vec![Person { name: "A\r\nBcc: <x@example.org>".into(), ..cecilia() }], "x", 0).is_none());
    let e = Email::new(ME, vec![Person { name: "A\r\nBcc: <x@example.org>".into(), ..cecilia() }], vec![], "x", "", vec![]).unwrap();
    assert!(!String::from_utf8(e.message()).unwrap().contains("\r\nBcc"));
    let e = Email::new(ME, vec![Person { name: "\"boss@example.com\" <boss@example.com>, Bob".into(), ..cecilia() }], vec![], "x", "", vec![]).unwrap();
    assert_eq!(e.to()[0].name, "'boss example.com' boss example.com , Bob", "a name cannot pose as an address");
}

#[test]
fn a_large_email_goes_through() {
    let t = trial();
    let mut t2 = t.0.clone();
    t2.google.patience = Duration::from_secs(20); // a test build is slow at this size
    let a = connected(&t2);
    let e = Email::new(ME, vec![cecilia()], vec![], "Large", "Hi", vec![File { name: "large.bin".into(), bytes: vec![7; 20 * 1024 * 1024] }]).unwrap();
    let id = block_on(a.write(&e, None)).unwrap();
    assert_eq!(block_on(a.send(&id, &e)), Sent::Yes);
}

/// For an independent reader: writes the hard email to the file named in `ESYPILOT_MAIL_OUT`.
#[test]
#[ignore]
fn write_a_sample() {
    std::fs::write(std::env::var("ESYPILOT_MAIL_OUT").unwrap(), hard().message()).unwrap();
}
