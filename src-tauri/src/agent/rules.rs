//! What EsyPilot does by itself, what it asks first and what it never does (Milestone 4 plan, section 6). Decided here
//! on the control as it is now, whatever the model says. Words on a label can miss a risky control, so this stands beside
//! permission for each app, a card for buttons without a name, and Stop.
use crate::automation::apps::App;
use crate::automation::tools::{classify, Kind, Risk, Seen, Target};
use crate::automation::{excel, files, input};
use crate::gmail::people::{valid, words};
use std::path::Path;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Rule {
    Go,
    /// Asks every time. Says why, for the card.
    Ask(&'static str),
    Refuse(&'static str),
}
use Rule::{Ask, Go, Refuse};

const NO_PASSWORDS: &str = "EsyPilot never uses password managers or sign-in windows.";
const NO_MONEY: &str = "EsyPilot never uses banking or payment apps.";
const NO_TERMINALS: &str = "EsyPilot never uses terminals, script windows, the Run box or the registry editor.";
const NOT_ITSELF: &str = "EsyPilot never operates its own windows.";
const NO_PAYING: &str = "EsyPilot does not buy or pay for anything.";
pub const NO_SECRETS: &str = "EsyPilot never touches passwords or card details.";
const NOT_THE_DESKTOP: &str = "EsyPilot does not operate the taskbar or the desktop.";
const UNDOABLE: &str = "This may not be possible to undo.";

/// Beginnings of program file names and Store app ids.
const NEVER: &[(&str, &[&str])] = &[
    (NOT_ITSELF, &["esypilot"]),
    (NOT_THE_DESKTOP, &["searchhost.exe", "searchapp.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "shellhost.exe", "lockapp.exe"]),
    (NO_PASSWORDS, &["1password", "bitwarden", "keepass", "lastpass", "dashlane", "nordpass", "enpass", "roboform", "protonpass", "proton pass", "keeperpassword",
        "keeper password", "authy", "credentialuibroker", "consent.exe", "logonui"]),
    (NO_TERMINALS, &["cmd.exe", "command prompt", "cmder", "conhost", "openconsole", "powershell", "pwsh", "windows powershell", "windowsterminal", "microsoft.windowsterminal",
        "wt.exe", "bash", "git-bash", "git bash", "git cmd", "mintty", "wsl", "ubuntu", "debian", "kali", "alacritty", "wezterm", "conemu", "putty", "python", "idle (python",
        "wscript", "cscript", "mshta", "regedit", "registry editor", "mmc.exe", "microsoft.windows.shell.rundialog"]),
];
/// Whole names, too short or too common to match as a beginning.
const NEVER_NAMED: &[&str] = &["cmd", "terminal", "run", "node.exe", "node.js", "hyper.exe", "kitty.exe", "tabby.exe"];
/// Anywhere in the name.
const NEVER_PARTS: &[(&str, &[&str])] = &[
    (NO_PASSWORDS, &["authenticator", "password"]),
    (NO_MONEY, &["bank", "paypal", "wallet", "revolut", "venmo", "monzo", "coinbase", "binance", "kraken", "metamask", "ledger live", "trezor", "electrum", "exodus", "metatrader", "robinhood"]),
    (NO_TERMINALS, &["terminal.exe", "command prompt", "powershell"]),
];
/// Window classes of consoles, whichever program they belong to.
const CONSOLES: &[&str] = &["consolewindowclass", "cascadia_hosting_window_class", "pseudoconsolewindow", "mintty", "virtualconsoleclass"];

/// Whether an app is one EsyPilot never uses. `app` is `apps::identity`, or a name on the Start menu.
pub fn never(app: &str) -> Option<&'static str> {
    let app = app.trim().to_lowercase();
    let begins = NEVER.iter().find(|(_, l)| l.iter().any(|n| app.starts_with(n))).map(|(why, _)| *why);
    let named = NEVER_NAMED.contains(&app.as_str()).then_some(NO_TERMINALS);
    begins.or(named).or_else(|| NEVER_PARTS.iter().find(|(_, l)| l.iter().any(|n| app.contains(n))).map(|(why, _)| *why))
}

/// The taskbar and the desktop: their windows belong to File Explorer, and from them everything else can be started.
const SHELL: &[&str] = &["shell_traywnd", "shell_secondarytraywnd", "progman", "workerw"];

/// As `never`, for a window: consoles, the taskbar, and every dialog of File Explorer, because the Run box is one.
pub fn never_window(app: &str, class: &str) -> Option<&'static str> {
    let class = class.to_lowercase();
    if CONSOLES.contains(&class.as_str()) || (app == "explorer.exe" && class == "#32770") {
        return Some(NO_TERMINALS);
    }
    if SHELL.contains(&class.as_str()) {
        return Some(NOT_THE_DESKTOP);
    }
    never(app)
}

/// Apps that may be opened and brought forward, but not read or operated.
pub fn open_only(app: &str) -> Option<&'static str> {
    const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe", "librewolf.exe", "iexplore.exe", "waterfox.exe", "chromium.exe"];
    const SYSTEM: &[&str] = &["windows.immersivecontrolpanel", "systemsettings.exe", "microsoft.sechealthui", "microsoft.windows.sechealthui", "securityhealth"];
    if BROWSERS.contains(&app) {
        return Some("EsyPilot can open a browser but does not work inside web pages yet.");
    }
    SYSTEM.iter().any(|s| app.starts_with(s)).then_some("EsyPilot can open Windows' settings but does not change them.")
}

/// Whether the person named this app: its whole name, with or without its maker. Words with a "no" in them name nothing,
/// because "not in Notepad" would otherwise open it.
/// shortcut: everyday words that are also apps ("replace the word") count as naming them, until requests are really parsed.
pub fn named(said: &str, app: &str) -> bool {
    const NO: &[&str] = &["not", "no", "never", "without", "don", "dont", "except", "instead", "avoid", "ne", "pas", "sans", "nicht", "kein", "keine", "ohne", "statt"];
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let (said, mut app) = (words(said), words(app));
    if app.len() > 1 && matches!(app[0].as_str(), "microsoft" | "google") {
        app.remove(0);
    }
    !app.is_empty() && !said.iter().any(|w| NO.contains(&w.as_str())) && said.windows(app.len()).any(|w| w == app)
}

pub const NO_ADDRESS: &str = "This address is not in the person's own words, so no email goes there. Give the person's name instead, or use ask_person.";

/// Whether every word of this name is the person's own.
/// shortcut: everyday words that are also names ("will") count, until requests are really parsed; the card shows who it is.
pub fn said(heard: &[String], name: &str) -> bool {
    let heard: Vec<String> = heard.iter().flat_map(|t| words(t)).collect();
    let name = words(name);
    !name.is_empty() && name.iter().all(|w| heard.contains(w))
}

/// What looks like an email address in a text, whole, whether it is a good one or not.
pub fn addresses(text: &str) -> Vec<String> {
    let parts = text.split(|c: char| c.is_whitespace() || ",;:<>()[]\"“”„«»".contains(c));
    parts.map(|p| p.trim_matches(['.', '!', '?', '\'', '’', '‘'])).filter(|p| p.contains('@')).map(String::from).collect()
}

/// This address as the person wrote or said it, letter for letter. None if they did not.
pub fn own_address(heard: &[String], address: &str) -> Option<String> {
    heard.iter().flat_map(|t| addresses(t)).find(|a| a.eq_ignore_ascii_case(address) && valid(a))
}

/// "Send it", said or typed at the card: that is no click (D-071).
pub fn means_send(text: &str) -> bool {
    const PLAIN: &[&str] = &["send", "it", "this", "that", "the", "email", "mail", "message", "now", "off", "please", "yes", "yeah", "yep", "ok", "okay", "just", "go", "ahead", "do", "sure", "and", "fine", "good", "looks", "s"];
    words(text).iter().all(|w| PLAIN.contains(&w.as_str()))
}

/// Files that never go out as an attachment: programs and scripts, and folders.
pub fn attach(path: &Path) -> Rule {
    if !path.exists() {
        return Refuse("The file cannot be read any more. Look for it again and write the email again.");
    }
    if path.is_dir() {
        return Refuse("A folder cannot be attached. Find the file in it.");
    }
    if files::runs_code(path) { Refuse("EsyPilot never attaches programs or scripts.") } else { Go }
}

/// `named`: the person named this app. Opening any other one asks (owner, D-060).
pub fn open_app(app: &App, named: bool) -> Rule {
    let id = app.id.to_lowercase();
    let file = id.rsplit(['\\', '/']).next().unwrap_or("");
    if let Some(why) = never(&app.name).or_else(|| never(file)) {
        return Refuse(why);
    }
    if [".bat", ".cmd", ".ps1", ".vbs", ".js", ".msc"].iter().any(|e| file.ends_with(e)) {
        return Refuse(NO_TERMINALS);
    }
    if has(&app.name, &["uninstall", "uninstaller", "remove", "setup", "installer", "install", "repair", "reset", "désinstaller", "deinstallieren"]) {
        return Ask("It looks like an installer or uninstaller.");
    }
    if id.contains("://") || file.ends_with(".url") {
        return Ask("It opens a web page.");
    }
    if named { Go } else { Ask("You did not name this app.") }
}

/// Folders that are never searched: another computer's, a whole drive, everybody's or one person's whole folder, and
/// where Windows and programs keep their own data. None if the folder may be asked for.
pub fn folder(path: &Path) -> Option<&'static str> {
    const SYSTEM: &[&str] = &["windows", "program files", "program files (x86)", "programdata", "appdata", "$recycle.bin", "system volume information", "windowsapps"];
    const HERE: &str = "Give documents, downloads, desktop, pictures, music, videos, or a full path on this PC such as D:\\Projects.";
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let mut chars = text.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) || chars.next() != Some(':') || chars.next() != Some('\\') || text[3..].contains(':') {
        return Some(HERE);
    }
    let parts: Vec<&str> = text[3..].split('\\').filter(|p| !p.is_empty()).collect();
    if parts.contains(&"..") {
        return Some(HERE);
    }
    if parts.iter().any(|p| p.starts_with('.') || SYSTEM.contains(&p.trim_end_matches(['.', ' ']))) {
        return Some("EsyPilot does not look in system folders or folders with programs' own data.");
    }
    if parts.is_empty() || (parts[0] == "users" && parts.len() < 3) {
        return Some("That is too much at once. Name a folder inside it.");
    }
    None
}

pub fn open_file(path: &Path) -> Rule {
    if files::known_kind(path) { Go } else { Ask("EsyPilot does not know this kind of file, and opening it could run something.") }
}

fn has(text: &str, words: &[&str]) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w))
}

fn has_phrase(text: &str, phrases: &[&str]) -> bool {
    let text = text.to_lowercase().replace('’', "'").replace('&', "");
    phrases.iter().any(|p| text.contains(p))
}

/// A field that is about a password or a payment card, whether or not the app marks it as one.
pub fn secret(label: &str) -> bool {
    has(label, &["pin"]) || about_secrets(label) // on a button, "Pin" is something else
}

fn about_secrets(label: &str) -> bool {
    has(label, &["cvv", "cvc", "iban", "passcode", "passphrase"])
        || has_phrase(label, &["password", "passwort", "kennwort", "mot de passe", "card number", "kartennummer", "numéro de carte", "security code"])
}

/// Beside the words `classify` knows: they save over something, run something or reach other people.
const ALSO_ASK: &[&str] = &[
    "save", "print", "erase", "discard", "overwrite", "replace", "reset", "empty", "clear", "share", "upload", "install", "uninstall", "run", "call", "accept", "agree", "approve", "allow",
    "subscribe", "unsubscribe", "enregistrer", "imprimer", "effacer", "écraser", "remplacer", "vider", "partager", "installer", "désinstaller", "exécuter", "appeler", "accepter", "autoriser",
    "speichern", "drucken", "verwerfen", "überschreiben", "ersetzen", "leeren", "zurücksetzen", "teilen", "hochladen", "installieren", "deinstallieren", "ausführen", "anrufen", "akzeptieren", "zulassen",
];
const PAYING: &[&str] = &["pay", "buy", "purchase", "checkout", "donate", "payer", "acheter", "commander", "bezahlen", "kaufen", "bestellen"];
const YES: &[&str] = &["ok", "yes", "continue", "proceed", "oui", "continuer", "ja", "weiter", "fortfahren"];

fn label(text: &str) -> Rule {
    if about_secrets(text) {
        return Refuse(NO_SECRETS);
    }
    if has(text, &["terminal", "powershell"]) || has_phrase(text, &["command prompt", "as administrator", "als administrator", "tant qu'administrateur"]) {
        return Refuse(NO_TERMINALS);
    }
    if has(text, PAYING) || has_phrase(text, &["place order", "place your order", "order now"]) {
        return Refuse(NO_PAYING);
    }
    let press = Target { name: text.into(), role: "button", ..Target::default() };
    if classify(&Kind::Invoke, &press) != Risk::Reversible || has(text, ALSO_ASK) || has_phrase(text, &["don't save", "ne pas enregistrer", "nicht speichern"]) {
        return Ask(UNDOABLE);
    }
    Go
}

/// Pressing, ticking, choosing or clicking a control.
pub fn press(kind: &Kind, seen: &Seen) -> Rule {
    let t = &seen.target;
    if *kind == Kind::Expand {
        return Go;
    }
    // In File Explorer, pressing an item starts it, whatever it is. `open_file` looks at what it opens.
    if t.app.eq_ignore_ascii_case("explorer.exe") && matches!(kind, Kind::Invoke | Kind::Click) {
        if matches!(t.role, "list item" | "data item" | "tree item") {
            return Refuse("EsyPilot does not start files from File Explorer. Use find_files and open_file.");
        }
        if has(&t.name, &["open", "ouvrir", "öffnen"]) {
            return Ask("It opens what is selected, which could run a program.");
        }
    }
    for text in [&t.name, &t.automation_id] {
        match label(text) {
            Go => {}
            // Selecting something named "Pay slip" pays nothing.
            Refuse(NO_PAYING) if *kind == Kind::Select => return Ask(UNDOABLE),
            other => return other,
        }
    }
    if classify(kind, t) != Risk::Reversible {
        return Ask(UNDOABLE);
    }
    if !t.name.chars().any(char::is_alphanumeric) {
        return Ask("This control has no name EsyPilot can read.");
    }
    // "OK" says nothing by itself: what it does is in the dialog's question.
    if has(&t.name, YES) {
        match seen.around.iter().map(|a| label(a)).find(|r| *r != Go) {
            Some(Refuse(NO_PAYING)) => return Refuse(NO_PAYING),
            Some(_) => return Ask(UNDOABLE),
            None => {}
        }
    }
    Go
}

pub fn menu(path: &[String]) -> Rule {
    path.iter().map(|p| label(p)).find(|r| *r != Go).unwrap_or(Go)
}

/// Characters that are commands and not text: sent to a field, 0x16 pastes and 0x08 deletes.
fn commands(text: &str) -> bool {
    text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r'))
}

fn no_text(seen: &Seen, text: &str) -> Option<Rule> {
    if secret(&seen.target.name) || secret(&seen.target.automation_id) {
        return Some(Refuse(NO_SECRETS));
    }
    commands(text).then_some(Refuse("The text holds control characters, which EsyPilot does not type."))
}

/// Setting a field. `ours` is what EsyPilot itself wrote there earlier in this task.
pub fn set_text(seen: &Seen, text: &str, ours: Option<&str>) -> Rule {
    if let Some(r) = no_text(seen, text) {
        return r;
    }
    let first = text.trim_start().chars().next().unwrap_or(' ');
    if excel::is_cell(&seen.target.app, seen.target.role, &seen.target.name) && (matches!(first, '=' | '@') || (matches!(first, '+' | '-') && text.contains(char::is_alphabetic))) {
        return Ask("It enters a formula, which can also fetch something from elsewhere.");
    }
    // Choosing another item loses nothing, as with radio buttons.
    let chooses = seen.choice && label(text) == Go;
    if chooses || seen.text.is_empty() || seen.text == text || ours == Some(&seen.text) { Go } else { Ask("It replaces text that is already there.") }
}

pub fn type_text(seen: &Seen, text: &str) -> Rule {
    if let Some(r) = no_text(seen, text) {
        return r;
    }
    let enter = classify(&Kind::Keys("Enter".into()), &seen.target) == Risk::Consequential;
    if text.contains('\n') && (enter || seen.target.role != "document") {
        return Ask("It presses Enter, which can send or confirm something.");
    }
    // Moving into a field selects everything in it in many apps, and then typing replaces it.
    if seen.text.is_empty() || seen.at_caret { Go } else { Ask("It can replace text that is already there.") }
}

/// Keys that only move about or close a menu. Every other key asks.
const SAFE_KEYS: &[&str] = &["up", "down", "left", "right", "tab", "shift+tab", "esc", "escape", "pageup", "pagedown", "home", "end"];

pub fn safe_keys(chord: &str) -> bool {
    SAFE_KEYS.contains(&chord.to_lowercase().replace(' ', "").as_str())
}

pub fn keys(seen: &Seen, chord: &str) -> Rule {
    let chord = chord.to_lowercase().replace(' ', "");
    let parts: Vec<&str> = chord.split('+').collect();
    if parts.iter().any(|p| input::vk(p).is_none()) {
        return Refuse("One of these keys is not known. Write keys like Ctrl+Shift+Home.");
    }
    let any = |k: &[&str]| parts.iter().any(|p| k.contains(p));
    // These act on Windows and not on the app: Win+R is the Run box.
    if any(&["win", "super"]) || (any(&["alt"]) && any(&["tab", "esc", "escape", "space"])) || (any(&["ctrl", "control"]) && any(&["esc", "escape"])) {
        return Refuse("EsyPilot does not press keys that belong to Windows. Use open_app or bring_forward.");
    }
    if any(&["enter", "return", "space"]) {
        if let r @ Refuse(_) = press(&Kind::Invoke, seen) {
            return r;
        }
    }
    if safe_keys(&chord) { Go } else { Ask("A key like this can change or send something.") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, role: &'static str) -> Seen {
        Seen { target: Target { name: name.into(), role, app: "x.exe".into(), ..Target::default() }, text: String::new(), at_caret: false, choice: false, filled: vec![], around: vec![] }
    }

    fn pressed(name: &str) -> Rule {
        press(&Kind::Invoke, &seen(name, "button"))
    }

    #[test]
    fn apps_never_used() {
        for app in ["powershell.exe", "PowerShell_ISE.exe", "WindowsTerminal.exe", "cmd.exe", "Command Prompt", "Developer Command Prompt for VS 2026", "Terminal", "Run", "python3.13.exe", "pythonw.exe", "regedit.exe",
            "Registry Editor", "wscript.exe", "Git Bash", "KeePassXC.exe", "1Password.exe", "Bitwarden", "Microsoft Authenticator", "consent.exe", "CredentialUIBroker.exe", "MyBank.exe", "PayPal", "Ledger Live.exe", "esypilot.exe", "EsyPilot"] {
            assert!(never(app).is_some(), "{app}");
        }
        for app in ["excel.exe", "notepad.exe", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "explorer.exe", "olk.exe", "chrome.exe", "Runner's Log", "Node Editor", "Paint", "esytype.exe"] {
            assert!(never(app).is_none(), "{app}");
        }
        assert!(never_window("anything.exe", "ConsoleWindowClass").is_some(), "a console, whichever program it belongs to");
        assert!(never_window("explorer.exe", "#32770").is_some() && never_window("excel.exe", "#32770").is_none() && never_window("explorer.exe", "CabinetWClass").is_none() && never_window("explorer.exe", "Shell_TrayWnd").is_some());
        assert!(open_only("chrome.exe").is_some() && open_only("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel").is_some() && open_only("excel.exe").is_none());
    }

    #[test]
    fn opening_apps_and_files() {
        let any = |name: &str, id: &str, named| open_app(&App { name: name.into(), id: id.into(), store: false, from_start: true }, named);
        let app = |name: &str, id: &str| any(name, id, true);
        assert!(matches!(any("Notepad", "notepad.exe", false), Ask(_)) && matches!(any("Command Prompt", "cmd.exe", false), Refuse(_)));
        assert_eq!(app("Excel", "Microsoft.Office.EXCEL.EXE.15"), Go);
        assert_eq!(app("Google Chrome", "Chrome"), Go);
        assert!(matches!(app("Uninstall Thing", "x"), Ask(_)) && matches!(app("Thing help", "https://thing.example"), Ask(_)));
        assert!(matches!(app("Tools", "{1AC14E77}\\WindowsPowerShell\\v1.0\\powershell.exe"), Refuse(_)) && matches!(app("Start server", "C:\\x\\start.bat"), Refuse(_)));
        assert_eq!(open_file(Path::new("C:\\x\\a.PDF")), Go);
        assert!(matches!(open_file(Path::new("C:\\x\\a.xlsm")), Ask(_)) && matches!(open_file(Path::new("C:\\x\\a")), Ask(_)));
    }

    #[test]
    fn an_app_is_named_by_its_whole_name() {
        for (said, app) in [("Open Excel", "Excel"), ("add it up in excel.", "Microsoft Excel"), ("Open Google Chrome", "Google Chrome"), ("start chrome", "Google Chrome"), ("use Paint 3D", "Paint 3D")] {
            assert!(named(said, app), "{said}: {app}");
        }
        for (said, app) in [("Find the latest PDF", "Notepad"), ("Open Paint", "Paint 3D"), ("Excellent", "Excel"), ("Write it down, but not in Notepad", "Notepad"), ("don’t open Word", "Word"), ("Open it", "Microsoft"), ("", ""), ("Open", "…")] {
            assert!(!named(said, app), "{said}: {app}");
        }
    }

    #[test]
    fn folders_never_searched() {
        for p in ["\\\\server\\share\\x", "//server/share", "\\\\?\\C:\\x\\y", "C:\\", "D:", "D:x", "relative", "C:\\Users", "C:\\Users\\Ada", "C:\\Users\\Ada\\AppData\\Local", "C:\\Users\\Ada\\.ssh", "C:\\Windows\\System32",
            "C:/Program Files/x", "C:\\x\\..\\Windows", "C:\\Windows.\\x", "C:\\x:stream"] {
            assert!(folder(Path::new(p)).is_some(), "{p}");
        }
        for p in ["C:\\Users\\Ada\\Documents", "D:\\AI Projects", "d:/work/2026"] {
            assert!(folder(Path::new(p)).is_none(), "{p}");
        }
    }

    #[test]
    fn buttons_that_ask_and_buttons_never_pressed() {
        for name in ["Apply", "Next", "Bold", "New sheet", "Cancel", "Sort by name", "OK"] {
            assert_eq!(pressed(name), Go, "{name}");
        }
        for name in ["Send", "Delete", "Löschen", "Envoyer", "Save", "Don’t save", "Print…", "Replace all", "", "×", "…"] {
            assert!(matches!(pressed(name), Ask(_)), "{name}");
        }
        for name in ["Pay now", "Buy", "Place your order", "Jetzt kaufen", "Show password", "Passwort anzeigen"] {
            assert!(matches!(pressed(name), Refuse(_)), "{name}");
        }
        assert_eq!(pressed("Pin to taskbar"), Go);
        assert!(secret("PIN") && matches!(set_text(&seen("PIN", "edit"), "1234", None), Refuse(_)));
        assert!(matches!(pressed("Open in Terminal"), Refuse(_)) && matches!(pressed("Run as administrator"), Refuse(_)));
        let mut file = seen("setup.exe", "list item");
        assert_eq!(press(&Kind::Invoke, &file), Go);
        file.target.app = "Explorer.EXE".into();
        assert!(matches!(press(&Kind::Invoke, &file), Refuse(_)) && matches!(press(&Kind::Click, &file), Refuse(_)) && press(&Kind::Select, &file) == Go);
        (file.target.name, file.target.role) = ("Open".into(), "button");
        assert!(matches!(press(&Kind::Invoke, &file), Ask(_)));
        let mut by_id = seen("Go", "button");
        by_id.target.automation_id = "risk_send".into();
        assert!(matches!(press(&Kind::Click, &by_id), Ask(_)), "the hidden id counts too");
        assert_eq!(press(&Kind::Expand, &seen("Send options", "combo box")), Go, "opening a list does nothing yet");
        assert!(matches!(press(&Kind::Select, &seen("Pay slip.pdf", "list item")), Ask(_)), "selecting it pays nothing");
        assert!(matches!(menu(&["File".into(), "Delete".into()]), Ask(_)) && menu(&["File".into(), "Recent".into()]) == Go);
    }

    #[test]
    fn choosing_in_a_list_replaces_nothing() {
        let mut s = seen("Size", "combo box");
        s.text = "Small".into();
        assert!(matches!(set_text(&s, "Medium", None), Ask(_)), "one that can be typed in holds the person's text");
        s.choice = true;
        assert_eq!(set_text(&s, "Medium", None), Go);
        assert!(matches!(set_text(&s, "Delete everything", None), Ask(_)));
    }

    #[test]
    fn ok_is_judged_by_the_question_it_answers() {
        let mut s = seen("OK", "button");
        s.around = vec!["Dialog closed".into()];
        assert_eq!(press(&Kind::Invoke, &s), Go);
        s.around = vec!["Do you want to delete these 12 files?".into()];
        assert!(matches!(press(&Kind::Invoke, &s), Ask(_)));
        s.around = vec!["Pay 20.00 now?".into()];
        assert!(matches!(press(&Kind::Invoke, &s), Refuse(_)));
    }

    #[test]
    fn text_replaced_or_typed() {
        let mut s = seen("Name", "edit");
        assert_eq!((set_text(&s, "Ada", None), type_text(&s, "Ada")), (Go, Go), "an empty field");
        assert!(matches!(type_text(&s, "Ada\n"), Ask(_)), "a line break is Enter");
        s.text = "Grace".into();
        assert!(matches!(set_text(&s, "Ada", None), Ask(_)) && matches!(set_text(&s, "", None), Ask(_)) && matches!(type_text(&s, "Ada"), Ask(_)));
        assert_eq!((set_text(&s, "Grace", None), set_text(&s, "Ada", Some("Grace"))), (Go, Go), "nothing changes, or EsyPilot wrote it");
        s.at_caret = true;
        assert_eq!(type_text(&s, "Ada"), Go, "adds at the caret");
        assert!(matches!(set_text(&s, "a\u{16}", None), Refuse(_)) && matches!(type_text(&s, "\u{8}"), Refuse(_)) && matches!(type_text(&s, "a\tb"), Refuse(_)));
        assert!(matches!(set_text(&seen("Password", "edit"), "x", None), Refuse(_)) && matches!(type_text(&seen("Card number", "edit"), "4"), Refuse(_)));
        let mut mail = seen("Message", "document");
        assert_eq!(type_text(&mail, "a\nb"), Go, "a line break in a document");
        mail.target.app = "olk.exe".into();
        assert!(matches!(type_text(&mail, "a\nb"), Ask(_)), "in a mail or chat app Enter can send");
    }

    #[test]
    fn keys_outside_the_safe_list_ask() {
        let s = seen("Notes", "edit");
        for k in ["Tab", "Shift+Tab", "Down", "Esc", "PageUp", "Home"] {
            assert_eq!(keys(&s, k), Go, "{k}");
        }
        for k in ["Enter", "Space", "Ctrl+S", "Alt+F4", "Delete", "Ctrl+V", "Shift+Home", "Backspace", "a"] {
            assert!(matches!(keys(&s, k), Ask(_)), "{k}");
        }
        for k in ["Win+R", "Alt+Tab", "Ctrl+Esc", "Ctrl+Shift+Esc", "Alt+Space", "Hyper+X", ""] {
            assert!(matches!(keys(&s, k), Refuse(_)), "{k}");
        }
        assert!(matches!(keys(&seen("Pay now", "button"), "Enter"), Refuse(_)));
    }
}
