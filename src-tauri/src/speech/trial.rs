//! Tests of voice in. `--hear <full|room in frames> <clips...>` turns sound clips into text, one line of JSON each, in
//! the form EsyType's bench/accuracy/score.py reads. `--voice-test <out.json> <clips folder> --show-tasks <file>` presses
//! the real shortcut in the running app, with clips in place of the microphone and scripted tasks, and then opens the
//! real microphone and asks Windows whether it was open. Replies are spoken aloud and measured by Windows' own meter. What the microphone hears is not kept or reported.
use super::*;
use crate::selftest::{bring_main_forward, keys, sleep, Check};
use crate::set_state;
use windows::Win32::Media::Audio::{eCapture, eRender};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LWIN, VK_MENU, VK_SPACE};

/// Memory now and at its highest, in MB.
fn memory() -> (usize, usize) {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m, std::mem::size_of_val(&m) as u32) };
    (m.WorkingSetSize >> 20, m.PeakWorkingSetSize >> 20)
}

pub fn hear(args: &[String]) -> i32 {
    let Some((how, clips)) = args.split_first() else { return 2 };
    let room = how.parse().ok();
    if room.is_none() && how != "full" {
        return 2;
    }
    let at = Instant::now();
    let mut model = match missing().map(String::from).map_or_else(Model::load, Err) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let load = at.elapsed().as_secs_f32();
    for clip in clips {
        let at = Instant::now();
        let heard = samples(Path::new(clip)).map_err(|e| e.to_string()).and_then(|pcm| model.hear_with(&pcm, room));
        let took = at.elapsed().as_secs_f32();
        match heard {
            Ok(h) => println!("{}", json!({"clip": clip, "text": h.text, "again": h.again, "transcribe_s": took})),
            Err(e) => println!("{}", json!({"clip": clip, "error": e})),
        }
    }
    println!("{}", json!({"summary": true, "load_s": load, "peak_ws_mb": memory().1}));
    0
}

/// What Windows lists for this program on the default microphone (`eCapture`) or speaker (`eRender`): how many streams
/// are live, and how loud they are, 0 to 1.
fn streams(on: windows::Win32::Media::Audio::EDataFlow) -> windows::core::Result<(usize, f32)> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{Endpoints::IAudioMeterInformation, *};
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let sessions = all.GetDefaultAudioEndpoint(on, eConsole)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        let (mut n, mut loud) = (0, 0f32);
        for i in 0..sessions.GetCount()? {
            let s: IAudioSessionControl2 = sessions.GetSession(i)?.cast()?;
            if s.GetProcessId().is_ok_and(|p| p == std::process::id()) && s.GetState()? == AudioSessionStateActive {
                n += 1;
                loud = loud.max(s.cast::<IAudioMeterInformation>()?.GetPeakValue()?);
            }
        }
        Ok((n, loud))
    }
}

pub fn run(app: AppHandle, args: Vec<String>) {
    std::thread::spawn(move || {
        let (Some(out), Some(clips)) = (args.first().map(PathBuf::from), args.get(1).map(PathBuf::from)) else { std::process::exit(2) };
        sleep(3000);
        let mut checks = vec![];
        let replies = |on| app.state::<Shared>().settings.lock().unwrap().speak = on;
        replies(false); // so that a reply does not change the states these look at
        checks_of(&app, &clips, &mut checks);
        replies(true);
        speaking(&app, &mut checks);
        replies(false);
        checks.push(microphone(&app));
        let failed = checks.iter().filter(|c| c.pass != Some(true)).count();
        let _ = std::fs::write(&out, serde_json::to_string_pretty(&checks).unwrap_or_default());
        std::process::exit(if failed == 0 { 0 } else { 1 });
    });
}

const COMBO: [VIRTUAL_KEY; 3] = [VK_LWIN, VK_MENU, VK_SPACE];

fn down(app: &AppHandle) -> bool {
    bring_main_forward(app) && keys(&COMBO.map(|k| (k, true)), 15).is_ok()
}

/// Whatever is in front, the keys come up again.
fn up() {
    let up: Vec<_> = COMBO.iter().rev().map(|&k| (k, false)).collect();
    if keys(&up, 5).is_err() {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        for (vk, _) in up {
            let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } };
            unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) };
        }
    }
}

fn state(app: &AppHandle) -> &'static str {
    *app.state::<Shared>().state.lock().unwrap()
}

fn until(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if done() {
            return true;
        }
        sleep(10);
    }
    false
}

/// Holds the shortcut, "says" the clip and lets go. Gives the states seen and how long the text took.
fn say(app: &AppHandle, clip: PathBuf) -> (Vec<&'static str>, u128) {
    *CLIP.lock().unwrap() = Some(clip);
    let mut seen = vec![];
    if !down(app) {
        return (vec!["the keys could not be pressed"], 0);
    }
    until(1000, || state(app) == "listening");
    sleep(500);
    seen.push(state(app));
    up();
    let at = Instant::now();
    until(1000, || state(app) != "listening");
    seen.push(state(app));
    until(15000, || state(app) == "idle");
    seen.push(state(app));
    (seen, at.elapsed().as_millis())
}

fn checks_of(app: &AppHandle, clips: &Path, checks: &mut Vec<Check>) {
    let mut add = |name, pass: bool, detail: String| checks.push(Check { name, pass: Some(pass), detail });
    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    let t = told.clone();
    use tauri::Listener;
    app.get_webview_window("dodo").expect("Dodo’s window").listen("voice://said", move |e| t.lock().unwrap().push(e.payload().into()));
    let last = || std::mem::take(&mut *told.lock().unwrap()).join(" ");
    let view = || agent::shown().map(|c| c.view());
    let clip = |n: &str| clips.join(format!("{n}.f32"));
    let all = ["listening", "hearing", "idle"];

    let (seen, ms) = say(app, clip("question"));
    let asked = until(3000, || view().is_some_and(|v| v.state == State::Question));
    let v = view();
    add("a spoken request starts the task", seen == all && asked && v.as_ref().is_some_and(|v| v.heard), format!("{seen:?}, text after {ms} ms, request {:?}", v.map(|v| v.request)));
    let (seen, _) = say(app, clip("answer"));
    let done = until(3000, || view().is_some_and(|v| v.state == State::Done));
    add("a question is answered by voice", seen == all && done, format!("{seen:?}, {:?}, told {}", view().map(|v| v.state), last()));

    say(app, clip("card"));
    let asked = until(3000, || view().is_some_and(|v| v.state == State::Approval));
    say(app, clip("yes"));
    sleep(500);
    let said = last();
    add("a card is not approved by voice", asked && view().is_some_and(|v| v.state == State::Approval) && said.contains("Use the buttons"), format!("{:?}, told {said}", view().map(|v| v.state)));
    say(app, clip("stop"));
    let stopped = until(3000, || view().is_some_and(|v| v.state == State::Cancelled));
    add("a spoken stop stops the task", stopped, format!("{:?}, told {}", view().map(|v| v.state), last()));

    say(app, clip("stop"));
    let said = last();
    add("stop with nothing running starts no task", said.contains("nothing to stop") && !agent::running(), said);
    let before = view().map(|v| v.request);
    say(app, "none".into());
    let said = last();
    add("silence starts no task", said.contains("heard no words") && !agent::running() && view().map(|v| v.request) == before, said);

    // Esc twice while the keys are held, as `on_esc_twice` does it, and while the recording becomes text.
    *CLIP.lock().unwrap() = Some(clip("question"));
    let pressed = down(app) && until(1000, || state(app) == "listening");
    cancel();
    let shut = until(500, || !OPEN.load(SeqCst));
    up();
    sleep(1500);
    add("cancelled while speaking, nothing is used", pressed && shut && !agent::running() && last().is_empty() && state(app) == "idle", format!("pressed {pressed}, closed {shut}, state {}", state(app)));
    let pressed = down(app) && until(1000, || state(app) == "listening");
    sleep(400);
    up();
    let hearing = until(500, || state(app) == "hearing");
    cancel();
    until(15000, || state(app) == "idle");
    sleep(300);
    add("cancelled before it is text, nothing is used", pressed && hearing && !agent::running() && last().is_empty(), format!("pressed {pressed}, hearing {hearing}"));

    let tapped = down(app);
    up();
    sleep(1500);
    add("a tap records nothing", tapped && !agent::running() && last().is_empty() && state(app) == "idle", format!("state {}", state(app)));

    let before = memory();
    let (_, ms) = say(app, clip("long"));
    let peak = memory().1;
    sleep(1000);
    let after = memory().0;
    last();
    add("the memory is given back", after < before.0 + 60, format!("before {} MB, highest so far {peak} MB, a second after {after} MB, {ms} ms", before.0));
    set_state(app, "idle");
}

/// How long after `since` this program was last heard, watching until it has been quiet for 0.7 s (words have gaps).
fn quiet_after(since: Instant) -> u128 {
    let mut last = Instant::now();
    let mut heard = since;
    while last.elapsed() < Duration::from_millis(700) {
        if streams(eRender).is_ok_and(|s| s.1 > 0.0005) {
            last = Instant::now();
            heard = last;
        }
        sleep(5);
    }
    heard.duration_since(since).as_millis()
}

/// The spoken replies, aloud: what is said, when, and how fast each way of stopping them is.
fn speaking(app: &AppHandle, checks: &mut Vec<Check>) {
    let mut add = |name, pass: bool, detail: String| checks.push(Check { name, pass: Some(pass), detail });
    let sound = || streams(eRender).is_ok_and(|s| s.1 > 0.0005);
    // About ten seconds, so that silence is never only its end.
    let long = "This is a long sentence that EsyPilot says only in this test, so that there is enough time to see how quickly it stops when somebody presses a key or wants to talk.";

    let line = "Which timesheet do you mean?";
    let heard = say::voice(line).map_err(|e| e.to_string()).and_then(|s| {
        let pcm: Vec<f32> = s.data.chunks_exact(2 * s.channels as usize).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        Model::load()?.hear(&to_16k(&pcm, s.rate as f32)).map(|h| h.text)
    });
    add("a reply can be understood", heard.as_ref().is_ok_and(|h| words(h).concat() == words(line).concat()), format!("said {line:?}, heard {heard:?}"));

    let before = memory().0;
    let _ = panel::begin(app, "Find the latest report", false);
    let asked = until(3000, || agent::shown().is_some_and(|c| c.view().state == State::Question));
    let at = Instant::now();
    let began = until(3000, sound);
    let wait = at.elapsed().as_millis();
    let shown = state(app);
    let lasted = quiet_after(at);
    let rest = until(1000, || state(app) == "idle");
    let closed = until(3000, || streams(eRender).is_ok_and(|s| s.0 == 0));
    add("a question is said aloud", asked && began && shown == "speaking" && rest && closed, format!("heard {wait} ms after it came up, state {shown}, over after {lasted} ms, then {}; the speaker is closed again {closed}; memory {before} MB, then {} MB", state(app), memory().0));

    agent::stop_current();
    until(2000, || !agent::running());
    let _ = panel::begin(app, "Find the latest report", false);
    let began = until(3000, sound);
    let at = Instant::now();
    agent::stop_current();
    let took = quiet_after(at);
    add("stopping the task stops the sentence", began && took < 300 && !agent::running(), format!("began {began}, last heard {took} ms after the stop"));

    say::say(app, long.into());
    let began = until(3000, sound);
    *CLIP.lock().unwrap() = Some("none".into());
    let at = Instant::now();
    let pressed = down(app);
    let took = quiet_after(at);
    say::say(app, long.into());
    sleep(1500);
    let kept = !sound() && state(app) == "listening";
    up();
    add("the shortcut stops it, and nothing is said while the person talks", began && pressed && took < 500 && kept, format!("began {began}, last heard {took} ms after the test began to press the keys; quiet while they were held {kept}"));
    until(15000, || state(app) == "idle");
    let told = until(3000, sound); // "heard no words" is said too
    say::stop();
    add("a problem with the recording is said", told, String::new());
    sleep(1000);

    say::say(app, long.into());
    let began = until(3000, sound);
    let count = || app.state::<Shared>().esc_twice.load(SeqCst);
    let n = count();
    let child = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(["--press-esc", "120"]).spawn());
    let seen = until(5000, || count() > n);
    let at = Instant::now();
    let took = quiet_after(at);
    let code = child.and_then(|mut c| c.wait()).ok().and_then(|s| s.code());
    add("Esc twice stops it", began && seen && code == Some(0) && took < 300, format!("began {began}, seen {seen}, last heard {took} ms after the second Esc"));
    sleep(1300);

    app.state::<Shared>().settings.lock().unwrap().speak = false;
    let _ = panel::begin(app, "Find the latest report", false);
    let asked = until(3000, || agent::shown().is_some_and(|c| c.view().state == State::Question));
    add("nothing is said when it is turned off", asked && !until(2000, sound), format!("asked {asked}"));
    agent::stop_current();
    until(2000, || !agent::running());
}

/// The real microphone: open while the keys are held and closed after, by Windows' own list.
fn microphone(app: &AppHandle) -> Check {
    *CLIP.lock().unwrap() = None;
    let in_use = || streams(eCapture).ok().map(|s| s.0 > 0);
    let before = in_use();
    let at = Instant::now();
    let pressed = down(app);
    let live = until(3000, || state(app) == "listening");
    let opened = at.elapsed().as_millis();
    sleep(1000);
    let during = in_use();
    up();
    let at = Instant::now();
    let closed = until(3000, || in_use() == Some(false));
    let took = at.elapsed().as_millis();
    until(15000, || state(app) == "idle");
    // A tap, too.
    let tapped = down(app);
    up();
    sleep(1500);
    let after = in_use();
    agent::stop_current(); // whatever was said near the PC
    Check {
        name: "the microphone is open only while the keys are held",
        pass: Some(pressed && live && tapped && before != Some(true) && during == Some(true) && closed && after == Some(false)),
        detail: format!("Windows says: before {before:?}, held {during:?}, let go {closed} within {took} ms, after a tap {after:?}. Listening shown {opened} ms after the test began to press"),
    }
}
