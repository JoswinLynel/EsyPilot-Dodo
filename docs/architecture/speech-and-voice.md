# Speech and voice

Status: proposed in Milestone 0. Numbers are EsyType's measurements on the same PC (`EsyType/docs/testing/2026-11-17-stt-dev-pc.md`), not new tests. Voice in was built in Milestone 4, step 8; its own measurements are in the [plan](../milestones/m4-plan.md#10-the-screens) and the choices in D-061. Not built: the choice of model and microphone, the prompt with names, and spoken replies.

## 1. Pipeline

```
hold shortcut ─▶ microphone (cpal, chosen device) ─▶ release
   ─▶ voice activity trim (Silero, bundled) ─▶ Whisper (whisper-rs) ─▶ transcript ─▶ orchestrator
reply text ─▶ Windows SpeechSynthesizer (OneCore voice) ─▶ speaker
```

EsyType already runs this capture-trim-transcribe chain reliably on this PC. EsyPilot reuses the approach and copies the proven code into its own codebase (no shared crate; the products stay separate).

## 2. Push to talk

- **Default:** hold the shortcut to talk, tap it to open the text box. The release of a chord shortcut comes from the global-shortcut plugin; single-key options (such as Right Ctrl) need the low-level keyboard hook, as in EsyType's `keyhook.rs`.
- **Collision:** EsyType owns Ctrl+Space and offers Right Ctrl, Right Alt or Right Shift as single keys. EsyPilot's default must avoid all of them. Default: **Win+Alt+Space** (D-028, replacing Ctrl+Alt+Space from D-013, which was taken on the development PC). A new shortcut is registered before it is saved, and one that stops working is shown, never silent.
- Held-key repeats arrive as new presses; only the first press counts until release (EsyType 0.14.1).
- The microphone stream is opened at press and closed at release, so Windows' own microphone-in-use indicator is accurate; the listening state shows in Dodo or the capsule the whole time.

## 3. Recognition

- **Engine:** whisper.cpp through `whisper-rs` 0.16, built with the MSVC optimisation flags and portability settings EsyType needed (release flags forwarded to CMake, static runtime, AVX2 without native tuning; without the flags whisper.cpp builds unoptimised and runs about 7 times slower).
- **Models:** the owner's line-up from EsyType: Tiny, Base, Small. Only the selected one is downloaded, resumable and checked against SHA-256. Default Base (`base.en` Q5_1, 60 MB, about 345 MB of memory).
- **Names:** Whisper's initial prompt is filled with words the agent is likely to hear (app names and, with permission, contact names the Outlook adapter has already seen), so "Cecilia" is less likely to become "Sicilia".
- **No streaming in the first release.** Whisper is not a streaming recogniser; partial results mean decoding the same audio over and over, which on four cores would compete with the apps being automated. Transcription starts the moment the key is released.

## 4. Latency

What the owner asked for and what this PC does:

| Model | 5 s clip | 10 s clip | Accuracy (WER, small set) | Meets 0.5 to 2 s? |
|---|---|---|---|---|
| Tiny | 1.27 s | 1.18 s | 5.6% | Yes |
| Base | 2.34 s | 2.56 s | 3.4% | No, about 0.5 s over |
| Small | 8.22 s | 8.45 s | 4.1 to 4.3% | No |

Commands are short (two to five seconds of speech), but Whisper processes a full 30 s window whatever the clip length, which is why 5 s and 10 s cost the same. Shortening that window (`audio_ctx`) brought Base down to 0.34 s for 5 s clips, but made the model repeat sentences on 2 of 18 clips.

Recommendation:

1. Ship Base as the default with the honest figure (about 2.5 s on this PC).
2. In Milestone 4, build the shortened window **with a repetition guard** (detect repeated output and fall back to the full window) and measure again, idle and under load, median and range. If it holds, Base reaches about 0.5 to 1.7 s.
3. Offer Tiny as the fast choice for slower PCs.
4. Do not add other recognisers (Moonshine, Parakeet and similar are faster on CPUs) without the owner's approval of the download and the evaluation, per the owner's rule on downloads.

## 5. Spoken replies

- Windows `SpeechSynthesizer` through WinRT, using OneCore voices. This PC has British English George, Hazel and Susan; default to an en-GB voice to match the British interface. No download.
- Only short replies are spoken (the summary, a question, an approval prompt); long content is shown, not read out.
- Built in Milestone 4, step 9 (`src-tauri/src/speech/say.rs`, D-062). `voice(text)` gives the sound, so a neural voice can take its place later.
- Speech stops when the shortcut is pressed, when Esc is pressed twice, or when the panel's stop button is used.
- The speaker is opened for each sentence and closed after it, because a running stream blocks Windows sleep. EsyType measured about 0.7 s for opening it on this PC; here a reply is heard about 0.2 s after it comes up, voice included.
- Nothing is said while the microphone is open. "Spoken replies" in Settings turns them off.

## 6. Later

- Continuous listening: opt-in, visible indicator at all times, wake phrase needs a model and a download, so it waits for the owner's approval.
- Cloud transcription: possible later as an explicit opt-in per provider; never silent.
- Local mode reuses this pipeline unchanged.
