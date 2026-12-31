//! Voice in (Milestone 4 plan, section 9): the microphone is open only while the shortcut is held, and what was said
//! becomes text on this PC with Whisper. The recording lives in memory, is never written or sent, and is gone as soon as
//! it is text. It stands on its own: no other dictation app is needed, used or looked for.
//! Capture and engine settings come from EsyType (audio.rs, stt.rs), where they were measured.
pub mod say;
pub mod trial;

use crate::agent::{self, Said, State};
use crate::{panel, Shared, HOLD_MS};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState, WhisperVadContext, WhisperVadContextParams, WhisperVadParams};

const SPEECH: &str = "ggml-base.en-q5_1.bin";
const VOICE: &str = "ggml-silero-v6.2.0.bin";
/// The microphone closes by itself after this, whatever the keys do.
const LONGEST: Duration = Duration::from_secs(60);
/// The physical cores of the development PC (EsyType, 21 Nov 2026: more threads are slow and unreliable under load).
const THREADS: i32 = 4;
/// Whisper listens in windows of 30 s, or 1500 frames. A window as long as the speech plus this room is far faster;
/// with less room it repeats sentences (EsyType's engine study, 25 Nov 2026).
const ROOM: i32 = 256;

const NOTHING: &str = "EsyPilot heard no words. Hold the keys while you speak, and check that the microphone is not muted.";
const MINUTE: &str = "EsyPilot listens for up to a minute at a time, and that has passed. This is what it heard. Send it, or change it first.";

/// The tests' stand-in for the microphone: raw 16 kHz f32 samples. A file that is not there is silence.
pub static CLIP: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The way to the recording under way: true to use it, false to drop it.
static TAKE: Mutex<Option<Sender<bool>>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);
/// Recordings that are being turned into text.
static HEARING: AtomicUsize = AtomicUsize::new(0);
/// How often the person pressed Esc twice; a recording from before the last time counts for nothing.
static CANCELS: AtomicU64 = AtomicU64::new(0);

fn models() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("models"))).unwrap_or_default()
}

/// Why this PC cannot turn speech into text, if it cannot.
pub fn missing() -> Option<&'static str> {
    // whisper.cpp is built for these (.cargo/config.toml) and would crash without them.
    if !(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c")) {
        return Some("This PC’s processor cannot run EsyPilot’s speech model, so type your request instead.");
    }
    let there = |f: &str| models().join(f).is_file();
    (!there(SPEECH) || !there(VOICE)).then_some("EsyPilot’s speech files are missing, so type your request instead.")
}

/// The shortcut went down. The microphone opens now and not when the press turns out to be a hold, or the first word
/// would be lost; a tap drops what it recorded.
pub fn press(app: &AppHandle) {
    say::stop(); // or the microphone hears it
    let (tx, rx) = channel();
    *TAKE.lock().unwrap() = Some(tx);
    let (app, cancels) = (app.clone(), CANCELS.load(SeqCst));
    // The question the person is answering is the one on screen now.
    let card = agent::shown().map(|c| c.view()).filter(|v| v.state == State::Question).map(|v| v.card);
    std::thread::spawn(move || {
        let taken = match missing() {
            Some(why) => Err(why.into()),
            None => record(&app, &rx),
        };
        if OPEN.swap(false, SeqCst) {
            show(&app);
        }
        match taken {
            Ok(None) => {}
            Ok(Some(t)) => understand(&app, t, card, cancels),
            // Said when the keys come up, so that a tap to type is not answered with it.
            Err(why) => {
                if rx.recv() == Ok(true) {
                    tell(&app, "", &why);
                }
            }
        }
    });
}

/// The shortcut came up: `keep` if it was held to talk.
pub fn release(keep: bool) {
    if let Some(tx) = TAKE.lock().unwrap().take() {
        let _ = tx.send(keep);
    }
}

/// Esc twice: the microphone closes and nothing of what was said is used.
pub fn cancel() {
    CANCELS.fetch_add(1, SeqCst);
    say::stop();
    release(false);
}

/// Dodo and the panel show "listening" exactly while the microphone is open.
fn show(app: &AppHandle) {
    let state = if OPEN.load(SeqCst) { "listening" } else if HEARING.load(SeqCst) > 0 { "hearing" } else { "idle" };
    let now = *app.state::<Shared>().state.lock().unwrap();
    if state != "idle" || matches!(now, "listening" | "hearing") {
        crate::set_state(app, state);
    }
}

fn tell(app: &AppHandle, text: &str, problem: &str) {
    let _ = app.emit_to("dodo", "voice://said", json!({"text": text, "problem": problem}));
    say::say(app, say::short(problem, problem));
}

struct Taken {
    /// 16 kHz mono.
    pcm: Vec<f32>,
    /// It was cut off after `LONGEST`.
    cut: bool,
    model: std::thread::JoinHandle<Result<Model, String>>,
}

/// Records until the keys come up. None: the recording is not wanted. The microphone is closed when this returns.
fn record(app: &AppHandle, rx: &Receiver<bool>) -> Result<Option<Taken>, String> {
    let start = Instant::now();
    let (heard, lost) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
    let clip = CLIP.lock().unwrap().clone();
    let (stream, rate) = match clip {
        Some(file) => {
            *heard.lock().unwrap() = samples(&file).unwrap_or_else(|_| vec![0.0; 16000]);
            (None, 16000.0)
        }
        None => open(heard.clone(), lost.clone()).map(|(s, r)| (Some(s), r))?,
    };
    let mut model = None;
    let cut = loop {
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(true) => break false,
            Ok(false) | Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !OPEN.load(SeqCst) && !heard.lock().unwrap().is_empty() {
            info!("voice: the microphone is open after {} ms", start.elapsed().as_millis());
            OPEN.store(true, SeqCst);
            show(app);
        }
        if lost.load(SeqCst) {
            return Err("The microphone stopped while you spoke. Check it, then try again.".into());
        }
        if model.is_none() && start.elapsed() >= Duration::from_millis(HOLD_MS) {
            model = Some(std::thread::spawn(Model::load)); // ready by the time the person has finished
        }
        if start.elapsed() >= LONGEST {
            break true;
        }
    };
    drop(stream);
    let pcm = to_16k(&std::mem::take(&mut *heard.lock().unwrap()), rate);
    Ok(Some(Taken { pcm, cut, model: model.unwrap_or_else(|| std::thread::spawn(Model::load)) }))
}

fn open(heard: Arc<Mutex<Vec<f32>>>, lost: Arc<AtomicBool>) -> Result<(cpal::Stream, f32), String> {
    let device = cpal::default_host().default_input_device().ok_or("EsyPilot found no microphone. Connect one, or check Windows’ sound settings.")?;
    let not = |e: cpal::Error| {
        warn!("the microphone did not open: {e}");
        "The microphone did not open. In Windows’ settings, under Privacy & security, Microphone, check that desktop apps may use it.".to_string()
    };
    let config = device.default_input_config().map_err(not)?;
    let rate = config.sample_rate() as f32;
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => capture::<f32>(&device, config.into(), heard, lost),
        cpal::SampleFormat::I16 => capture::<i16>(&device, config.into(), heard, lost),
        cpal::SampleFormat::I32 => capture::<i32>(&device, config.into(), heard, lost),
        cpal::SampleFormat::U16 => capture::<u16>(&device, config.into(), heard, lost),
        f => return Err(format!("EsyPilot cannot read this microphone’s sound format ({f}).")),
    }
    .map_err(not)?;
    stream.play().map_err(not)?;
    Ok((stream, rate))
}

fn capture<T: SizedSample + Send + 'static>(device: &cpal::Device, config: cpal::StreamConfig, heard: Arc<Mutex<Vec<f32>>>, lost: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    device.build_input_stream(
        config,
        move |data: &[T], _| heard.lock().unwrap().extend(data.chunks(channels).map(|f| f.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32)),
        move |e: cpal::Error| {
            // A glitch, a refused priority or a move to the new default device leaves the recording running.
            if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged) {
                lost.store(true, SeqCst);
            }
        },
        None,
    )
}

/// Each output sample is the average of the input it spans, which also removes most of what is above 8 kHz.
fn to_16k(input: &[f32], rate: f32) -> Vec<f32> {
    if (rate - 16000.0).abs() < 1.0 {
        return input.to_vec();
    }
    let ratio = rate as f64 / 16000.0;
    (0..(input.len() as f64 / ratio) as usize)
        .map(|i| {
            let a = (i as f64 * ratio) as usize;
            let b = (((i + 1) as f64 * ratio) as usize).clamp(a + 1, input.len());
            input[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect()
}

fn samples(file: &Path) -> std::io::Result<Vec<f32>> {
    Ok(std::fs::read(file)?.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn understand(app: &AppHandle, taken: Taken, card: Option<u64>, cancels: u64) {
    static ONE: Mutex<()> = Mutex::new(()); // at a time, in the order they were spoken
    HEARING.fetch_add(1, SeqCst);
    show(app);
    let at = Instant::now();
    let seconds = taken.pcm.len() as f32 / 16000.0;
    let heard = {
        let _one = ONE.lock().unwrap();
        // Its own thread, so that a crash in it ends this recording and not voice as a whole.
        let work = std::thread::spawn(move || {
            lower_priority();
            taken.model.join().map_err(|_| "loading crashed".to_string())??.hear(&taken.pcm)
        });
        work.join().unwrap_or_else(|_| Err("it crashed".into()))
    };
    HEARING.fetch_sub(1, SeqCst);
    if CANCELS.load(SeqCst) == cancels {
        match heard {
            Ok(h) => {
                // How long, never what.
                info!("voice: {seconds:.1} s of speech became {} words in {} ms{}", h.text.split_whitespace().count(), at.elapsed().as_millis(), if h.again { ", with the full window" } else { "" });
                let did = if h.text.is_empty() { Err(NOTHING.into()) } else if taken.cut { Err(MINUTE.into()) } else { act(app, &h.text, card) };
                if let Err(why) = did {
                    tell(app, &h.text, &why);
                }
            }
            Err(e) => {
                warn!("speech did not become text: {e}");
                tell(app, "", "EsyPilot could not turn your speech into text. Try again, or type your request.");
            }
        }
    }
    show(app);
}

#[derive(PartialEq, Debug)]
enum Order {
    Stop,
    Pause,
}

/// "Stop" and "pause", if that is all that was said.
fn order(text: &str) -> Option<Order> {
    let words = words(text);
    let words: Vec<_> = words.iter().map(String::as_str).filter(|w| !matches!(*w, "please" | "now" | "it" | "that" | "this" | "the" | "task")).collect();
    match words[..] {
        ["stop"] | ["cancel"] | ["stop", "stop"] => Some(Order::Stop),
        ["pause"] => Some(Order::Pause),
        _ => None,
    }
}

/// Does what was said, or says why not. No card is ever approved by voice (D-047); words at an email are a wish to
/// change it, and "send it" sends nothing (D-071).
fn act(app: &AppHandle, text: &str, card: Option<u64>) -> Result<(), String> {
    let Some(c) = agent::shown().filter(|c| !c.view().state.ended()) else {
        return if order(text).is_some() { Err("Nothing is running, so there is nothing to stop.".into()) } else { panel::begin(app, text, true) };
    };
    match (order(text), c.view().state) {
        (Some(Order::Stop), _) => c.stop(),
        (Some(Order::Pause), _) => c.pause(),
        (None, State::Question | State::Approval) if card.is_some_and(|n| c.answer(n, Said::Words(text.into()))) => {}
        (None, State::Question) => return Err("This question came up after you began to speak. Read it, then answer it.".into()),
        (None, State::Approval) => return Err("EsyPilot needs your OK first. Use the buttons on the card, or say stop.".into()),
        (None, State::Paused) => return Err("This task is paused. Use the button to go on, or say stop.".into()),
        _ => return Err("EsyPilot is still working on your last request. Say stop, or wait until it has finished.".into()),
    }
    Ok(())
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// A whole sentence or three or more words twice in a row, or any words three times in a row: how Whisper fills a window
/// that is too short. A person who really says it that way only waits a little longer.
fn repeats(text: &str) -> bool {
    let sentences: Vec<_> = text.split(['.', '!', '?']).map(words).filter(|s| !s.is_empty()).collect();
    let w = words(text);
    sentences.windows(2).any(|s| s[0] == s[1]) || (1..=w.len() / 2).any(|n| {
        let same = |i: usize| i + 2 * n <= w.len() && w[i..i + n] == w[i + n..i + 2 * n];
        (0..w.len()).any(|i| same(i) && (n >= 3 || same(i + n)))
    })
}

struct Heard {
    text: String,
    /// The short window repeated itself, so it was done again with the full one.
    again: bool,
}

struct Model {
    state: WhisperState,
    voice: WhisperVadContext,
}

impl Model {
    fn load() -> Result<Self, String> {
        let path = |f: &str| models().join(f).to_str().map(String::from).ok_or("the path is not text");
        let mut one = WhisperVadContextParams::new();
        one.set_n_threads(1);
        let voice = WhisperVadContext::new(&path(VOICE)?, one).map_err(|e| e.to_string())?;
        let whisper = WhisperContext::new_with_params(&path(SPEECH)?, WhisperContextParameters::default()).map_err(|e| e.to_string())?;
        Ok(Model { state: whisper.create_state().map_err(|e| e.to_string())?, voice })
    }

    fn hear(&mut self, pcm: &[f32]) -> Result<Heard, String> {
        self.hear_with(pcm, Some(ROOM))
    }

    /// `room`: None for the full window at once.
    fn hear_with(&mut self, pcm: &[f32], room: Option<i32>) -> Result<Heard, String> {
        // Whisper invents words where nobody speaks.
        if self.voice.segments_from_samples(WhisperVadParams::new(), pcm).is_ok_and(|mut s| s.next().is_none()) {
            return Ok(Heard { text: String::new(), again: false });
        }
        let window = room.map(|r| (pcm.len() as f64 / 16000.0 / 30.0 * 1500.0).ceil() as i32 + r).filter(|w| *w < 1500);
        if window.is_some() {
            let text = self.run(pcm, window)?;
            if !repeats(&text) {
                return Ok(Heard { text, again: false });
            }
        }
        Ok(Heard { text: self.run(pcm, None)?, again: window.is_some() })
    }

    fn run(&mut self, pcm: &[f32], window: Option<i32>) -> Result<String, String> {
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(THREADS);
        p.set_language(Some("en"));
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_suppress_nst(true); // no "[music]"
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        if let Some(w) = window {
            p.set_audio_ctx(w);
        }
        self.state.full(p, pcm).map_err(|e| e.to_string())?;
        let text: String = self.state.as_iter().map(|s| s.to_str_lossy().map(|c| c.into_owned()).unwrap_or_default()).collect();
        Ok(if words(&text).is_empty() { String::new() } else { text.trim().into() })
    }
}

/// The app being worked in stays responsive.
fn lower_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_speech_is_noticed_and_ordinary_speech_is_not() {
        for text in ["Find the latest PDF. Find the latest PDF.", "Open Excel. Open Excel. Open Excel.", "Well, find the latest PDF, find the latest PDF in Downloads", "you you you", "open paint. open paint."] {
            assert!(repeats(text), "{text}");
        }
        for text in ["", "Open Excel.", "Open Excel, open Word and open Paint.", "It is very, very late.", "Open the invoice and send the invoice to the office."] {
            assert!(!repeats(text), "{text}");
        }
    }

    #[test]
    fn only_a_plain_stop_stops() {
        for text in ["Stop.", "stop it", "Please stop now!", "Cancel that.", "Stop! Stop!", "Stop the task."] {
            assert_eq!(order(text), Some(Order::Stop), "{text}");
        }
        assert_eq!(order("Pause, please."), Some(Order::Pause));
        for text in ["Stop the music in Spotify", "Do not stop", "The one from 2026.", "Cancel my meeting", ""] {
            assert_eq!(order(text), None, "{text}");
        }
    }

    #[test]
    fn sound_becomes_16_khz() {
        let y = to_16k(&vec![0.5; 48000], 48000.0);
        assert!(y.len() == 16000 && y.iter().all(|v| (v - 0.5).abs() < 1e-6));
        assert_eq!(to_16k(&vec![0.0; 44100 * 60], 44100.0).len(), 16000 * 60);
        assert!(to_16k(&[], 48000.0).is_empty());
    }
}
