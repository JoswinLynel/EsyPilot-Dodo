//! Provider keys, in Windows Credential Manager only (D-007, D-041). Never in the database, a file, the log or a window.
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, ERROR_RETRY};
use windows::Win32::Security::Credentials::*;
use zeroize::Zeroize;

/// A key. It has no `Debug`, `Display`, `Clone` or `Serialize`, so it cannot be printed, logged or sent to a window by
/// accident; its memory is cleared when it is dropped.
pub struct Secret(String);

impl Secret {
    /// Pasted keys often bring spaces or a line break along. `None` if what is left cannot be a key.
    pub fn new(mut pasted: String) -> Option<Self> {
        let key = pasted.trim().to_string();
        pasted.zeroize();
        let s = Secret(key); // cleared on drop, also when refused below
        (!s.0.is_empty() && s.0.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize && s.0.bytes().all(|b| b.is_ascii_graphic())).then_some(s)
    }

    /// The only way to read it, for a request to the service it belongs to.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Where this run's keys live. Credential Manager is shared by everything this Windows user runs, so a run with its own
/// data folder (every test) also gets its own names and cannot see, change or remove the person's keys.
fn prefix() -> String {
    if cfg!(test) {
        // A test that starts a second program shares its keys with it, and removes them when that one was killed.
        let id = std::env::var("ESYPILOT_TEST_OF").unwrap_or_else(|_| std::process::id().to_string());
        return format!("EsyPilot-Test/unit-{id}");
    }
    match std::env::var_os("ESYPILOT_DATA_DIR") {
        Some(d) => format!("EsyPilot-Test/{}", d.to_string_lossy().replace(['\\', '/', ':'], "-")),
        None => "EsyPilot".into(),
    }
}

fn target(service: &str) -> HSTRING {
    HSTRING::from(format!("{}/{service}", prefix()))
}

/// The person's own key for a test that has its own data folder: read only, and only for the paid tests they agreed to
/// (`--gemini-tasks`, D-055).
pub fn load_for_paid_test(service: &str, address: &str) -> windows::core::Result<Option<Secret>> {
    read(&HSTRING::from(format!("EsyPilot/{service}")), address)
}

/// Windows loses changes made at the same moment and still reports success. So EsyPilot makes one at a time and looks
/// afterwards whether it is done.
// shortcut: another program's change in the same instant can still undo one unseen, until somebody meets that; a removed
// pass that comes back is already cancelled at Google
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn until(done: impl Fn() -> windows::core::Result<bool>, change: impl Fn() -> windows::core::Result<()>) -> windows::core::Result<()> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..5 {
        change()?;
        if done()? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(ERROR_RETRY.to_hresult().into())
}

/// Saves or replaces the key for `service`, tied to the address it may be sent to.
pub fn save(service: &str, address: &str, key: &Secret) -> windows::core::Result<()> {
    until(|| Ok(load(service, address)?.is_some_and(|k| k.0 == key.0)), || write(service, address, key))
}

fn write(service: &str, address: &str, key: &Secret) -> windows::core::Result<()> {
    let mut name: Vec<u16> = target(service).to_vec();
    name.push(0);
    let mut user: Vec<u16> = address.encode_utf16().chain([0]).collect();
    let mut blob = key.0.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        UserName: PWSTR(user.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE, // this user, this PC; does not roam
        ..Default::default()
    };
    let r = unsafe { CredWriteW(&c, 0) };
    blob.zeroize();
    r
}

/// The key for `service`, only if it was saved for exactly this address. `Ok(None)` if there is none.
pub fn load(service: &str, address: &str) -> windows::core::Result<Option<Secret>> {
    read(&target(service), address)
}

fn read(name: &HSTRING, address: &str) -> windows::core::Result<Option<Secret>> {
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    match unsafe { CredReadW(name, CRED_TYPE_GENERIC, None, &mut p) } {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
        Err(e) => return Err(e),
    }
    unsafe {
        let c = &*p;
        let same = !c.UserName.is_null() && c.UserName.to_string().is_ok_and(|u| u == address);
        let mut key = None;
        if !c.CredentialBlob.is_null() {
            let blob = std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize);
            if same {
                key = String::from_utf8(blob.to_vec()).ok().and_then(Secret::new);
            }
            blob.zeroize();
        }
        CredFree(p.cast());
        Ok(key)
    }
}

/// Removing a key that is not there is not an error.
pub fn remove(service: &str) -> windows::core::Result<()> {
    let delete = || match unsafe { CredDeleteW(&target(service), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(false),
        r => r.map(|_| true),
    };
    // Gone is when there is nothing left to delete.
    until(|| Ok(!delete()?), || delete().map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Name and last change of every credential that is not from a unit test.
    fn others() -> Vec<(String, u32, u32)> {
        let (mut n, mut list) = (0, std::ptr::null_mut());
        unsafe {
            match CredEnumerateW(None, None, &mut n, &mut list) {
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Vec::new(),
                r => r.unwrap(), // unreadable is not the same as unchanged
            }
            let mut all: Vec<_> = std::slice::from_raw_parts(list, n as usize)
                .iter()
                .map(|c| (**c).clone())
                .map(|c| (c.TargetName.to_string().unwrap(), c.LastWritten.dwHighDateTime, c.LastWritten.dwLowDateTime))
                .filter(|c| !c.0.contains("EsyPilot-Test/"))
                .collect();
            CredFree(list.cast());
            all.sort();
            all
        }
    }

    #[test]
    fn a_key_is_saved_replaced_and_removed_without_touching_others() {
        let before = others();
        let at = "https://one.example";
        let get = |address| load("trial", address).unwrap().map(|s| s.expose().to_string());
        assert_eq!(get(at), None);
        save("trial", at, &Secret::new("  invented-key-0001\r\n".into()).unwrap()).unwrap();
        assert_eq!(get(at).as_deref(), Some("invented-key-0001"));
        assert_eq!(get("https://two.example"), None, "a key is only for its own address");
        save("trial", at, &Secret::new("invented-key-0002".into()).unwrap()).unwrap();
        assert_eq!(get(at).as_deref(), Some("invented-key-0002"));
        remove("trial").unwrap();
        assert_eq!(get(at), None);
        remove("trial").unwrap();
        assert_eq!(others(), before, "the person's own credentials changed");
    }

    /// Windows loses changes when several are made at the same moment, and still reports success.
    #[test]
    fn changes_at_the_same_moment_are_not_lost() {
        let at = "https://one.example";
        let wrong: Vec<String> = std::thread::scope(|s| {
            let all: Vec<_> = (0..8)
                .map(|t| {
                    s.spawn(move || {
                        let mut wrong = Vec::new();
                        for i in 0..5 {
                            let name = format!("same-moment-{t}-{i}");
                            save(&name, at, &Secret::new(name.clone()).unwrap()).unwrap();
                            if load(&name, at).unwrap().is_none() {
                                wrong.push(format!("{name} not saved"));
                            }
                            remove(&name).unwrap();
                        }
                        wrong
                    })
                })
                .collect();
            all.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        let left: Vec<String> = (0..8).flat_map(|t| (0..5).map(move |i| format!("same-moment-{t}-{i}"))).filter(|n| load(n, at).unwrap().is_some()).collect();
        left.iter().for_each(|n| remove(n).unwrap());
        assert!(wrong.is_empty() && left.is_empty(), "{wrong:?}, still there: {left:?}");
    }

    #[test]
    fn what_cannot_be_a_key_is_refused() {
        for bad in ["", "   ", "two words", "caf\u{e9}-key", "line\nbreak"] {
            assert!(Secret::new(bad.into()).is_none(), "{bad:?}");
        }
        assert!(Secret::new("k".repeat(CRED_MAX_CREDENTIAL_BLOB_SIZE as usize + 1)).is_none());
    }
}
