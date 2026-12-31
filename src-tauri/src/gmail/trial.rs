//! `esypilot.exe --gmail-check`: the first contact with the real Google, with the sign-in saved in Settings. It keeps two
//! drafts, sends one email to the signed-in address itself after a click, and looks up two contacts. It prints how it
//! went and how long it took, never an address or a name that Google returned.
use super::account::{self, Account};
use super::mail::{Email, File, Sent};
use super::people::{Found, Person};
use super::settings::google;
use super::Problem;
use std::time::{Duration, Instant};

const SUBJECT: &str = "EsyPilot test: café, naïve, Größe, 日本語, 🙂";
/// What mail programs like to change: long lines, leading spaces and dots, quote marks, tags, other scripts.
const TEXT: &str = "Hello,\n\nThis is a test from EsyPilot. Nothing needs doing.\n\n  Two spaces before this line.\n.A dot at the start.\n> A line that looks like a quote.\nFrom here on: <b>not bold</b> & \"quotes\", 5 < 6.\nCafé, naïve, Größe, Ελλάδα, हिन्दी, العربية, 日本語, 🙂👩‍🚀\n\nA long line: one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twenty-one twenty-two.\n\nThe end\nEsyPilot";

/// Whether `to` is the signed-in address or a variant of it with a plus sign, which arrives in the same mailbox. This
/// check writes to nobody else.
fn own(me: &str, to: &str) -> bool {
    let (me, to) = (me.to_lowercase(), to.to_lowercase());
    let Some(((who, at), (name, place))) = me.split_once('@').zip(to.split_once('@')) else { return false };
    at == place && (name == who || name.strip_prefix(who).is_some_and(|rest| rest.starts_with('+')))
}

/// The only way this check makes an email.
fn email(me: &str, to: &str, cc: &[&str], subject: &str, text: &str, files: Vec<File>) -> Result<Email, String> {
    if !std::iter::once(&to).chain(cc).all(|a| own(me, a)) {
        return Err("This check writes only to your own address.".into());
    }
    let person = |a: &&str| Person { name: String::new(), address: a.to_string() };
    Email::new(vec![person(&to)], cc.iter().map(person).collect(), subject, text, files)
}

fn ask(text: &str) -> bool {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO};
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("EsyPilot Gmail check"), MB_YESNO | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
}

pub fn run() -> i32 {
    match tauri::async_runtime::block_on(go()) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            println!("{e}"); // a release build has no console: started with "| Out-Host", this is all PowerShell shows
            1
        }
    }
}

async fn go() -> Result<bool, String> {
    let account: Account = account::load(&google()).map_err(|p| p.to_string())?.ok_or("Connect Gmail in EsyPilot's Settings first, then start this again.")?;
    let mut good = true;
    let mut told = |what: &str, since: Instant, problem: Option<Problem>| {
        good &= problem.is_none();
        println!("{}  {what} ({} ms){}", if problem.is_none() { "PASS" } else { "FAIL" }, since.elapsed().as_millis(), problem.map(|p| format!(": {p} [{p:?}]")).unwrap_or_default());
    };

    let at = Instant::now();
    let contacts = account.check().await;
    told("Google accepts the sign-in", at, contacts.err());
    let contacts = contacts.map_err(|_| "Stopped here.")?;
    let me = account.address().ok_or("Google did not say which account this is. Stopped here.")?;
    let file = || File { name: "EsyPilot test – Größe.txt".into(), bytes: "One line, für Tests.\r\n".into() };
    let plus = me.replacen('@', "+copy@", 1);

    let plain = email(&me, &me, &[], "EsyPilot test: plain draft", "One line.", vec![])?;
    let at = Instant::now();
    told("A plain draft is kept", at, unkept(account.keep_draft(&plain).await));
    let full = email(&me, &me, &[&plus], SUBJECT, TEXT, vec![file()])?;
    let at = Instant::now();
    told("A draft with a copy, a file and many scripts is kept", at, unkept(account.keep_draft(&full).await));

    if ask(&format!("Send one test email from {me} to itself?\n\nSubject: {SUBJECT}\nCopy to: {plus}\nFile: a short text file\n\nNothing is sent to anyone else.")) {
        let at = Instant::now();
        match account.send(&full, None).await {
            Sent::Yes => told("The email is sent", at, None),
            Sent::No(p) => told("The email is sent", at, Some(p)),
            Sent::Unknown => {
                told("The email is sent", at, Some(Problem::Unexpected));
                println!("      It may have been sent. Look in Gmail under Sent.");
            }
            Sent::Asks(q) => {
                // Google says it does not ask about the person's own address, so this is worth knowing. Not sent.
                told("The email is sent", at, Some(Problem::SaidNo));
                println!("      Not sent. Google asked first, with {} choices: {}", q.choices.len(), q.choices.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join(" / "));
            }
            Sent::Already => unreachable!("sent once"),
        }
    } else {
        println!("----  The email was not sent, because you chose No.");
    }

    if !contacts {
        println!("----  Contacts are not allowed, so nobody was looked up.");
        return Ok(good);
    }
    let count = |f: &Found| match f {
        Found::One(_) => "one address, certain".to_string(),
        Found::Several(p) => format!("{} to choose from", p.len()),
        Found::Nobody => "nobody".into(),
    };
    let at = Instant::now();
    let found = account.find("Cecilia").await;
    told("Contacts can be searched", at, found.as_ref().err().copied());
    if let Ok(f) = &found {
        println!("      \"Cecilia\": {}", count(f));
    }
    if found.is_ok() && ask("Now add a contact at contacts.google.com with the test account:\n\nName: Quentin Moss\nEmail: your test address with +quentin before the @\n\nClick Yes as soon as it is saved. EsyPilot then measures how long Google needs to find it (up to three minutes). No skips this.") {
        let at = Instant::now();
        loop {
            match account.find("Quentin Moss").await {
                Ok(Found::Nobody) if at.elapsed() < Duration::from_secs(180) => tokio::time::sleep(Duration::from_secs(3)).await,
                Ok(f) => {
                    told("A new contact is found", at, matches!(f, Found::Nobody).then_some(Problem::Silent));
                    println!("      \"Quentin Moss\": {}", count(&f));
                    break;
                }
                Err(p) => {
                    told("A new contact is found", at, Some(p));
                    break;
                }
            }
        }
    }
    Ok(good)
}

/// Why a draft is not certainly in Gmail.
fn unkept(r: Result<bool, Problem>) -> Option<Problem> {
    match r {
        Ok(true) => None,
        Ok(false) => Some(Problem::Unexpected),
        Err(p) => Some(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_writes_to_nobody_else() {
        let me = "Sam.Reed@gmail.com";
        for to in ["sam.reed@gmail.com", "sam.reed+copy@GMAIL.com"] {
            assert!(own(me, to), "{to}");
        }
        for to in ["sam.reedy@gmail.com", "sam@gmail.com", "sam.reed@gmail.com.example.com", "x+sam.reed@gmail.com", "sam.reed@example.com", "", "sam.reed"] {
            assert!(!own(me, to), "{to}");
            assert!(email(me, to, &[], "s", "t", vec![]).is_err() && email(me, me, &[to], "s", "t", vec![]).is_err());
        }
        assert!(email(me, me, &["sam.reed+copy@gmail.com"], SUBJECT, TEXT, vec![]).is_ok());
    }
}
