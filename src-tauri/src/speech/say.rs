//! Voice out (Milestone 4 plan, step 9): one short sentence when a task ends or needs the person, in a voice that is
//! part of Windows (D-010). It says nothing while the person talks, and stops when they press the shortcut, press Esc
//! twice, answer or stop the task. The words are never saved, sent or logged.
use super::{OPEN, TAKE};
use crate::agent::{self, Control, State, View};
use crate::Shared;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use windows::core::HSTRING;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::*;

/// Longer than this is shown and not read out.
const LONGEST: usize = 200;

/// The sentence that may be heard: a newer one, or `stop`, takes its place.
static TURN: AtomicU64 = AtomicU64::new(0);

/// What is said about a task in this state, if anything. Never that something was done when it was not confirmed.
fn line(v: &View) -> Option<String> {
    let last = v.note.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default();
    Some(match v.state {
        State::Question => short(&v.note, "EsyPilot has a question. It is in the panel."),
        State::Approval => short(&v.ask.as_ref()?.title, "EsyPilot needs your OK."),
        State::Paused => short(&v.ask.as_ref().filter(|a| !a.title.is_empty())?.title, "EsyPilot needs you."), // no title: the person paused it
        State::Done => short(if v.told.is_empty() { &v.note } else { &v.told }, "Done. The answer is in the panel."),
        State::Failed if v.help.is_some() => format!("{} {}", if v.unsure { "Not confirmed." } else { "Not finished." }, short(&v.note, "The panel says why.")),
        State::Failed if v.unsure => "Not confirmed. Please check the last step in the app.".into(),
        // The model's words come first and can sound like success; EsyPilot's own line is last.
        State::Failed if last.starts_with("Not ") => short(last, "Not finished. The panel says why."),
        State::Failed => format!("Not finished. {}", short(last, "The panel says why.")),
        _ => return None,
    })
}

/// The first sentence, without the marks models write around words. `long` if it is too long to listen to.
/// shortcut: English voices read every language; choose the voice by the text once EsyPilot speaks others.
pub fn short(text: &str, long: &str) -> String {
    let text = text.trim().lines().next().unwrap_or_default().replace(['*', '`', '#'], "");
    let mut end = text.len();
    for (i, c) in text.char_indices().filter(|(_, c)| matches!(c, '.' | '?' | '!')) {
        let word = text[..i].rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().chars().count();
        // Not after "e.g", "Dr" or "2".
        if text[i + 1..].starts_with(char::is_whitespace) && (c != '.' || word > 2) {
            end = i + 1;
            break;
        }
    }
    let first = text[..end].trim();
    if first.is_empty() || first.chars().count() > LONGEST { long.into() } else { first.into() }
}

/// Says what the shown task's new state needs said, and stops saying what an earlier one did.
pub fn follow(app: &AppHandle) {
    static LAST: Mutex<Option<(Weak<Control>, State, u64)>> = Mutex::new(None);
    let shown = agent::shown().map(|c| (c.view(), c));
    {
        let now = shown.as_ref().map(|(v, c)| (Arc::downgrade(c), v.state, v.card));
        let mut last = LAST.lock().unwrap();
        let same = match (&*last, &now) {
            (Some((a, s, n)), Some((b, t, m))) => a.ptr_eq(b) && s == t && n == m,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        *last = now;
    }
    match shown.filter(|(_, c)| !c.stopped()).and_then(|(v, _)| line(&v)) {
        Some(text) => say(app, text),
        None => stop(),
    }
}

/// Says it on its own thread, in place of what is being said.
pub fn say(app: &AppHandle, text: String) {
    stop();
    if !app.state::<Shared>().settings.lock().unwrap().speak {
        return;
    }
    let (app, turn) = (app.clone(), TURN.fetch_add(1, SeqCst) + 1);
    std::thread::spawn(move || {
        static ONE: Mutex<()> = Mutex::new(());
        let at = Instant::now();
        let sound = match voice(&text) {
            Ok(s) => s,
            Err(e) => return warn!("a reply could not be spoken: {e}"),
        };
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // The panel shows it too, so what comes up while the person talks is not said later.
        if TURN.load(SeqCst) == turn && !OPEN.load(SeqCst) && TAKE.lock().unwrap().is_none() {
            info!("voice: a reply of {} words was ready after {} ms", text.split_whitespace().count(), at.elapsed().as_millis());
            mood(&app, "idle", "speaking");
            if let Err(code) = sound.play(|| TURN.load(SeqCst) == turn) {
                warn!("Windows did not play a reply (error {code})");
            }
            mood(&app, "speaking", "idle");
        }
    });
}

/// Dodo speaks only when nothing else is going on: listening and "stopped" win.
fn mood(app: &AppHandle, from: &str, to: &'static str) {
    if *app.state::<Shared>().state.lock().unwrap() == from {
        crate::set_state(app, to);
    }
}

/// Quiet, at once. Waits for nothing, because the keyboard hook's helper calls it.
pub fn stop() {
    TURN.fetch_add(1, SeqCst);
}

/// 16-bit sound.
pub struct Sound {
    pub channels: u16,
    pub rate: u32,
    pub data: Vec<u8>,
}

impl Sound {
    /// Plays to the end, or until `go_on` says no. The speaker is open only as long as this takes.
    fn play(&self, go_on: impl Fn() -> bool) -> Result<(), u32> {
        let frame = 2 * self.channels;
        let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: self.channels, nSamplesPerSec: self.rate, nAvgBytesPerSec: self.rate * frame as u32, nBlockAlign: frame, wBitsPerSample: 16, cbSize: 0 };
        let mut out = HWAVEOUT::default();
        let mut head = WAVEHDR { lpData: windows::core::PSTR(self.data.as_ptr() as *mut u8), dwBufferLength: self.data.len() as u32, ..Default::default() };
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        let sure = |code: u32| if code == 0 { Ok(()) } else { Err(code) };
        // SAFETY: Windows only reads `data`, and `head` is its own until the reset has given it back.
        unsafe {
            sure(waveOutOpen(Some(&mut out), WAVE_MAPPER, &format, None, None, CALLBACK_NULL))?;
            let flags = AtomicU32::from_ptr(&raw mut head.dwFlags); // Windows sets it from another thread
            let mut played = sure(waveOutPrepareHeader(out, &mut head, size)).and_then(|_| sure(waveOutWrite(out, &mut head, size)));
            // An unplugged speaker never finishes: no reply is longer than half a minute.
            let end = Instant::now() + Duration::from_secs(30);
            while played.is_ok() && flags.load(Relaxed) & WHDR_DONE == 0 && go_on() {
                if Instant::now() > end {
                    played = Err(0);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            waveOutReset(out);
            waveOutUnprepareHeader(out, &mut head, size);
            waveOutClose(out);
            played
        }
    }
}

/// The sentence in a British voice, else in the one Windows chooses.
pub fn voice(text: &str) -> windows::core::Result<Sound> {
    let s = SpeechSynthesizer::new()?;
    let british = SpeechSynthesizer::AllVoices()?.into_iter().find(|v| v.Language().is_ok_and(|l| l == "en-GB"));
    if let Some(v) = british {
        s.SetVoice(&v)?;
    }
    let sound = s.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
    let size = sound.Size()? as u32;
    let r = DataReader::CreateDataReader(&sound.GetInputStreamAt(0)?)?;
    r.LoadAsync(size)?.join()?;
    let mut wav = vec![0; size as usize];
    r.ReadBytes(&mut wav)?;
    // A WAV file: channels at 22, rate at 24, bits at 34, then the part named "data".
    let two = |i: usize| u16::from_le_bytes([wav[i], wav[i + 1]]);
    let from = wav.windows(4).position(|b| b == b"data").map(|p| p + 8).filter(|p| *p >= 44 && *p <= wav.len() && two(34) == 16);
    let from = from.ok_or_else(|| windows::core::Error::new(windows::Win32::Foundation::E_UNEXPECTED, "the voice's sound is not 16-bit WAV"))?;
    let (channels, rate) = (two(22), two(24) as u32 | (two(26) as u32) << 16);
    Ok(Sound { channels, rate, data: wav.split_off(from) })
}

#[cfg(test)]
mod tests {
    use super::short;

    #[test]
    fn one_sentence_is_said() {
        let s = |t: &str| short(t, "long");
        assert_eq!(s("Which one do you mean? There are two."), "Which one do you mean?");
        assert_eq!(s("**Report 1.5.pdf** is open. It is from today."), "Report 1.5.pdf is open.");
        assert_eq!(s("Ask Dr. Who, e.g. now. Then wait."), "Ask Dr. Who, e.g. now.");
        assert_eq!(s("Excel is open\nThe app then showed: x"), "Excel is open");
        assert_eq!((s(""), s(&"word ".repeat(60))), ("long".into(), "long".into()));
    }
}
