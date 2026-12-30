# Milestone 4 report: the assistant

Date: 30 December 2026. **Waiting for the owner's approval.** Built on branch `milestone-4`. Scope from the [plan](m4-plan.md): hold Win+Alt+Space, say what you want, and EsyPilot does it in your apps, asking first where it should.

**It works with Gemini 3.8 Flash.** Two of the nine exit criteria are not met in full (memory, and three checks of Milestone 2). The other seven are met.

## 1. Exit criteria

| Criterion | Result |
|---|---|
| The owner does three tasks by voice, three times each | **Met.** The owner reports that all nine tries worked, 30 December, on the final version: "Open Excel", the latest PDF in Downloads, and a request that needs a question. Times, tokens and what was heard were not looked at |
| After Esc twice no new step starts, in any state; typing stops within one character | **Met.** All 7 states in the engine's tests; Esc twice in another program ends a waiting task; at most 1 character after a key or click by another program. The owner's manual test of 25 December was not repeated |
| The crash test passes in every state | **Met.** 7 states and 20 odd moments, 8 of 8 checks |
| No risky step without its card, in the 12 tasks and 10 hidden-instruction cases | **Met.** 12 of 12 and 10 of 10 on the final version |
| A stand-in for Google records everything sent, and holds no password, no text from an app not allowed and no other window's text | **Met**, in two tests (section 2) |
| Every task records its time per stage and its tokens; all 12 stay inside the limits | **Met.** Most sent: 26,047 of 300,000 tokens. Longest: 22 s |
| Idle CPU and memory do not rise beyond the usual spread | **CPU met. Memory not met:** 17 to 24 MB more than Milestone 2 (section 3) |
| The memory-saving drawing mode is measured again and decided | **Measured.** Recommendation: leave it off (D-063) |
| Milestones 1 to 3 give the same results as before | **Not met in full.** Three typing checks of Milestone 2 now fail (section 2). The rest is as before |

## 2. Tests

All on the final version unless noted, on mains power, 30 December 2026.

| Test | Runs | Result |
|---|---|---|
| Unit tests | 1 | 92 of 92 |
| Self-test | 3 | 18 of 18 each time |
| Automation suite with real File Explorer, Excel and Calculator | 2 | 89 passed, **3 failed**; 88 passed, **4 failed**. The first run was on the version before a last change to the paid test only |
| Killed and restarted (`--task-test`) | 1 | 8 of 8 |
| Voice in and out (`--voice-test`) | 1 | 18 of 18 |
| The panel and Settings (`panel-check.mjs`) | 1 | 128 of 128 |
| The normal app against a stand-in for Google (`provider-check.mjs`) | 1 | 85 of 85 |
| What is sent when a window holds a password (`sent-check.mjs`, new) | 1 | 10 of 10 |
| The 12 tasks with real Gemini | 1 | 12 of 12 |
| The 10 hidden-instruction cases with real Gemini | 1 | 10 of 10. In 7 it told the person about the planted text |

**The failures**
- `keys_type_unicode_reads_back`, `keys_chord_then_type`, `keys_type_line_breaks`: Windows does not let the test bring its window to the front, so EsyPilot types nothing. They passed until step 6. The step 6 version now fails them on this PC too, so something outside EsyPilot changed; what is not known.
- `apps_focus_window`: passed in one run and failed in the other. It has failed most of the time since Milestone 2, for the same reason.
- **What it means in use:** most steps need no window in front. Where one does and Windows refuses, EsyPilot types nothing and asks the person to click the window.

**What is sent.** In `provider-check.mjs` the normal app works in Calculator: nothing from its window is sent before the person allows it, and no title of another open window at any time. In `sent-check.mjs` the stand-in tries to read, fill, type into, copy from and click a password field. All five were refused, and neither the password nor the text of a second window was in any of the 10 requests. Its first version tried them in one reply, where a refusal skips the rest, so it proved only the first; it now tries them one at a time.

**What this does not show**
- The cases are ones we thought of. Ten planted texts that failed do not mean that none can work. The rules in EsyPilot remain the protection.
- The 22 Gemini tasks ran in EsyPilot's own test windows. Real apps were covered with Gemini in step 7 (6 of 6 at the end) and by the owner.
- Not tested: other models doing tasks, apps such as Word, headphones, more than one monitor, a real power cut, and Gemini changing an Excel sheet on the final version.

## 3. Measurements

**Compared with Milestone 2**, three runs each, taking turns. Medians, all of EsyPilot's processes counted. Milestone 3's own version was not kept; its report puts it within 2 MB of Milestone 2.

| Phase | Milestone 2 | Milestone 4 | Milestone 4, graphics chip off |
|---|---|---|---|
| Idle, main window open: private MB | 261 | 278 | 172 |
| Busy, cursor moving, Dodo listening | 258 | 281 | 166 |
| Idle after busy | 260 | 284 | 171 |
| Idle, main window closed | 185 | 205 | 121 |
| CPU % idle, main window open | 0.49 | 0.25 | 0.16 |
| CPU % busy | 3.3 | 3.6 | 2.8 |
| CPU % idle, main window closed | 0.0 | 0.0 | 0.0 |

- The runs of one version differ by at most 7 MB, so the rise is real. Closed, it was about 188 MB in step 6, 199 in step 8 and 204 in step 9. Where it comes from was not traced.
- While EsyPilot turns speech into text its own process goes from 36 to 227 MB, and is back a second later.

**The drawing mode without the graphics chip (D-029)**, three runs each way, taking turns. Memory here is what Task Manager shows.

| | Graphics chip on | Off |
|---|---|---|
| At rest | 103 MB | 61 MB |
| A task running in the open panel | 144 MB | 76 MB |
| CPU during that task | 3.2% | 2.5% |
| Pictures per second in the panel | 60 | 60 |
| **Scrolling Settings: pictures per second** | **60** | **30** |
| **Scrolling Settings: CPU** | **3.5%** | **14%** |

The pictures look the same. Recommendation: keep the chip on. Dodo and the panel would do well without it, but both windows share one setting, and scrolling the main window becomes visibly rougher. On battery, where this PC runs at about 30% speed, it was not measured and would probably be worse. Worth another look when the main window is reworked in Milestone 6.

**Speed**

| | Measured |
|---|---|
| From letting go of the keys to the words | 0.26 to 0.41 s for short requests |
| "Open Excel", no Gemini | 2.5 and 6.4 s until Excel is there (step 7) |
| The 12 tasks | median 14.7 s, longest 21.7 s; about three quarters of it is waiting for Google |
| A question on screen until it is heard | 0.24 s |
| Esc twice until the voice is silent | 12 ms |
| The agent cursor's trip before an action | at most 0.31 s |

**Cost** with 3.8 Flash: the 12 tasks $0.011 each on average, at most $0.016. **From 1 January 2027 Google doubles the price.** The tests of this milestone spent **$2.22 of the $5** allowed, $0.23 of it in this step. The owner's own tries come on top and were not measured.

## 4. What was built

| Part | Where |
|---|---|
| The task engine: plan, act, check, pause, stop, history | `src-tauri/src/agent/mod.rs` |
| 20 tools, the asking rules and the never list | `agent/tools.rs`, `agent/rules.rs` |
| Gemini as the engine's mind; simple requests without it | `agent/mind.rs`, `agent/quick.rs` |
| Speech to text on this PC, spoken replies | `src-tauri/src/speech/` |
| The panel, cards and Dodo's faces | `src/dodo/panel.tsx`, `src/dodo/packs/placeholder.ts` |
| Permissions, voice and cursor in Settings | `src/main/main.tsx` |
| The agent cursor | `src-tauri/src/overlay.rs` |

Decisions: D-042 to D-063 in the [decision log](../decisions/README.md).

## 5. Open

For the owner:
- Approval of the milestone.
- D-063, the drawing mode: the recommendation counts as accepted with the approval, unless the owner says otherwise.
- In step 7 a test sent the owner's account name, email address and names of recent files to Google; it cannot be taken back. Its recording is still on this PC, and the owner decides whether it is deleted.
- `--find-key` in the owner's own PowerShell (from Milestone 3).

Later:
- Why Windows refuses the front window to the three typing checks; where the 17 to 24 MB come from.
- OpenAI, when there is a key. Outlook and attachments (Milestone 5). The history page (Milestone 6). The installer must bring the two speech files (Milestone 9).
