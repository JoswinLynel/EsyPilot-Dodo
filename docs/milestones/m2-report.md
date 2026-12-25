# Milestone 2 report: Windows automation foundation

Date: 20 December 2026, revised until 25 December. **Approved by the owner on 25 December 2026, with step 10 (Outlook) still to do** and the open items in section 6. Built on branch `milestone-2` and merged into main on 25 December 2026. Scope from the [plan](m2-plan.md): the engine that finds windows and apps, reads them through UI Automation, operates controls and checks the result, with keyboard, mouse and OCR fallbacks, a risk gate and grants. **EsyPilot still cannot do tasks**: there is no AI (Milestone 3) and nothing a person can ask for (D-030). Every result below comes from the real engine against real windows, never from mocks. **Step 10 (new Outlook) has not been done**: it waits for the owner's account details, test mailbox and a supervised session, so the exit criteria about Outlook are open.

## Exit criteria

| Criterion (plan, section 9) | Status |
|---|---|
| Every tool passes against the fixture, including hang, stale, Unicode, foreground change and password | Met |
| Read-only inspection works on Explorer, Excel and new Outlook | Explorer and Excel met; Outlook waits for step 10 |
| A hung app gives "not responding" within its deadline and EsyPilot keeps answering | Met (1504 ms for a 1 s deadline plus 500 ms margin; longest gap 0 ms) |
| The Outlook spike report says go, go with Graph, or rethink | Open (step 10) |
| R2 actions refused without an approval token, shown by test | Met |
| Milestone 1 checks still pass; idle CPU and memory measured again against the targets | Met (section 3; the Esc-twice skips in section 2) |

## Review fixes (owner's review, 20 December 2026)

The owner did not approve the milestone with typing able to leak into another window, and asked for real tests of stopping when the person acts. Both are handled below. The rest of this report has been updated to match.

### Input leak: root cause

`SendInput` does not deliver keys to a window. It puts them in Windows' shared input queue, and Windows hands each one later to whichever window is in front at the moment it processes it. EsyPilot checked the window in front before each group of four characters, but keys already in the queue could not be recalled. If another window came forward in between, they went to it.

The automation test now shows this every time it runs. It types the old way through the queue, but only counts what happens instead of stopping anything (`diag_leak_without_gate`). In the four final runs, 1 to 3 key presses sent while the target was in front were delivered after the second window came forward, and 2 to 4 characters reached it.

A first fix checked every key again inside the keyboard hook, at the moment Windows processes it. It held back most keys but not all: in one of ten trials one character still got through, because Windows chooses the receiving window after the hook has run. Any fix that still goes through the shared queue keeps that gap, so it was dropped for typing.

### Input leak: the fix

Typing no longer uses the shared queue. Each character is sent straight to the field that has the keyboard focus, as a character message addressed to that field (`WM_CHAR`, sent and waited for). It cannot arrive anywhere else, whatever happens on screen. Before every character EsyPilot checks three things, and stops at once if any has changed:

- the target window is still the top-level window in front;
- the same field still has the focus;
- the person has not pressed a key or clicked. The keyboard and mouse hooks raise a stop the moment the person's input arrives.

Password protections are kept: a password field is still refused before anything is sent (`keys_refuse_password_and_enter_on_send` passes). A second check now refuses a password-style edit control at the field itself. Typing also refuses to start unless the focused field is the chosen element's own window.

Key chords such as Ctrl+A, and clicks, cannot be sent as messages addressed to one window, so they still use the queue. They now carry a tag, and the hook passes each press only while the target is still in front and no stop has been raised; otherwise it holds the press back. A click is also refused when another window covers the point. See the known limitations.

### Regression tests

- `keys_no_leak_when_window_changes`: while typing 2,000 characters, the test brings its second window forward once at least 20 have arrived. Ten trials per run. The test passes only if all ten stop with "another window came to the front" (or "Windows was switching windows"), the second window received nothing, and the target holds exactly the characters EsyPilot reports as delivered.
- `keys_no_leak_when_focus_moves`: while typing into one field, the test moves the focus to another field of the same window. Three trials per run: typing must stop, and the other field must receive nothing.

Results on the final build, four runs in a row (`m2-fix-9` to `-12`):

- window change: 40 of 40 trials clean, and 0 characters reached the second window;
- focus move: 12 of 12 trials clean;
- each run as a whole: 52 passed, 0 failed, 1 skipped (real apps not requested) and 2 diagnostics.

The Milestone 1 self-test then passed 16 of 16 twice, and the unit tests pass, 24 in all.

Earlier runs while building the fix found two cases where typing stopped without need. In both, no character went anywhere:

- Windows briefly reports no window in front while switching. This now stops with its own message, "Windows was switching windows".
- Windows briefly reports a control inside the target as the window in front. The window in front is now compared by its top-level window.

In every run since typing stopped using the queue, no character has reached another window or field.

### Stopping when the person acts: manual test

The automation test cannot act as a person: Windows marks its input as synthetic, and the hooks ignore synthetic input by design. A separate manual test was therefore built: `esypilot.exe --interrupt-test <result.json>`. It opens its own test window and gives two tests, each started with OK in a message box:

1. EsyPilot types slowly for up to 30 s; the person presses Shift once.
2. The same, but the person clicks once on an empty part of the test window.

Each test passes only if typing stopped for that reason ("you pressed a key", "you clicked"), before the end of the text, and the field holds exactly the characters EsyPilot reports. The time between the person's input and typing noticing it is recorded. A dry run, with both prompts cancelled, ran from start to finish and wrote its result file.

**Result: both FAILED when the owner ran it on 20 December 2026 at 17:33.** The investigation, the fix and the new tests are in the next section. The test has since been rebuilt and has to be run again.

## Second review fix: the manual interruption test failed

### What the result file and the log show

- Test 1 (press Shift): typing did not stop for the key. It stopped 13.1 s in, with 452 of 2,000 characters typed, for the reason "you clicked". It noticed the click 46.5 ms after it arrived, and the field held exactly the 452 characters.
- Test 2 (click): typing never stopped. All 2,000 characters were typed in 50 s.
- The log has only two lines: the keyboard hook installed at 17:33:36, and the self-test finished with 2 failures at 17:34:59. The old code logged nothing about what the hooks saw, so the log cannot settle the cause.

### The six questions

1. **Did the hooks detect the physical key and click?** Mostly not. One click was detected during test 1, so the mouse hook worked at that moment. The Shift press in test 1 and the click in test 2 were never counted.
2. **Did the hooks tell the person's input from EsyPilot's?** The old rule took an event as the person's only if Windows did not mark it as injected. Input that reaches Windows through software, such as touchpad drivers, key remappers and accessibility tools, is marked as injected, so it was ignored. The old code did not count ignored events, so this cannot be confirmed for the owner's run.
3. **Did the stop signal reach typing?** Yes, when a stop was raised. Test 1 noticed the click within 46.5 ms and typed nothing more.
4. **Did typing continue after the physical input?** Yes. In test 1 it continued after the Shift press, and in test 2 it continued to the end.
5. **Did the test's own message boxes or focus changes interfere?** Possibly. On this PC, keys sent while an EsyPilot window is in front have reached no low-level hook before (D-027, cause never found). Each test also began with a click on OK in EsyPilot's own message box. The new test checks this directly with two calibration steps.
6. **Why did both fail, and is it the same cause?** Most likely yes: the person's input either never reached the hooks or reached them flagged as injected and was ignored. A third possibility is that Windows silently removed a hook. Windows removes a low-level hook that answers too slowly, without telling the program, and the old code never checked. The old code recorded too little to tell these apart, so the fix closes all three and the new test records which one happens.

### The fix (D-033)

- **Only EsyPilot's own input is exempt.** Every key and mouse event EsyPilot sends carries its own tag. While it types, presses keys or clicks, any other event stops it at once: a key or button going down or up, a pointer move, a wheel turn. This applies whether Windows marks the event as hardware or as sent by a program. The stop message says which: "you pressed or released a key", or "another program sent a key".
- **The watch is proved all the time (heartbeat).** Every 100 ms EsyPilot sends a pair of tagged probe events through the same input queue as the keyboard and mouse: a key release of an unassigned key, and a pointer move of one pixel and back. Both hooks must answer before the next check, or the operation stops with "EsyPilot could no longer confirm that it sees keyboard and mouse input". The hooks swallow the probes, so no app sees them and the pointer does not move. This tests the real path, unlike a check that only shows EsyPilot can see its own messages.
- **Refuse before starting.** Before each operation the hooks are put back in place first in Windows' chain of hooks, on a thread with the highest priority. One beat must be answered within 100 ms, or nothing is typed or clicked. Typing also waits until no key or mouse button is held down.
- **Stop within one character.** The stop is checked before every character and throughout every pause between groups of characters, not only before the next group. Each run records how many characters arrived after the stop.
- **Diagnostics.** Each typing run logs counts only, never content: the input seen from hardware and from programs by kind, the heartbeats answered, the stop reason, the reaction time and the characters typed after the stop.

What the heartbeat cannot prove: that the person's own keyboard and mouse reach Windows at all. Only the manual test can show that.

### Data isolation

The manual test wrote to the owner's own EsyPilot folder, because nothing set its data folder. Now every test mode (`--self-test`, `--automation-test`, `--interrupt-test`) refuses to start unless `ESYPILOT_DATA_DIR` names a full path outside the owner's folder, and it refuses before anything is written. Unit test `tests_never_use_the_persons_data_folder` checks the rule. Automation check `tests_refuse_the_persons_data_folder` starts the real program three ways (variable unset, the owner's folder, a folder inside it). It confirms each refuses and that the owner's folder is unchanged. The manual test is now started with `scripts\interrupt-test.ps1`, which gives it its own folder.

The folder the failed test created, `%LOCALAPPDATA%\EsyAI\EsyPilot`, did not exist before the test: it was created at 17:33:35.987, the same millisecond as the test's first log line. It holds `esypilot.db` (28,672 bytes, with one permission row for `powershell.exe` and nothing else: no settings, no folder grants) and one log file of 200 bytes. A backup is in `D:\AI Projects\Tools\esypilot\runs\manual-interrupt\backup-of-real-EsyPilot-data\`. Nothing has been deleted.

### New regression tests

A separate program now stands in for the person: `esypilot.exe --send-input <key|click> <window>`. It sends Shift, or a left click where the pointer is, without EsyPilot's tag. It sends only if the test window is in front or under the pointer.

- `keys_stop_on_other_input_key`: the helper presses Shift while EsyPilot types 2,000 characters. Three trials. Typing must stop with "another program sent a key", with at most one character after the stop, and the field must hold exactly what was delivered.
- `keys_stop_on_other_input_click`: the same with a click on the test window's status line.
- `watch_lost_stops_typing`: in the middle of typing, the test really removes both hooks, as Windows would. The heartbeat must stop typing within two beats (220 ms). Three trials.
- `watch_missing_refuses_typing`: with the hooks removed, typing must refuse to start and type nothing; with them back, it must type again.
- `tests_refuse_the_persons_data_folder`: above.

Results on the final build, three runs in a row (`m2-watch-8` to `-10`):

| Check | Result |
|---|---|
| Helper's key stops typing | 9 of 9 trials; at most 1 character after the stop; noticed 0.2 to 4.0 ms after the key (first trial of each run) |
| Helper's click stops typing | 9 of 9 trials; at most 1 character after the stop; noticed 3.3 to 5.0 ms after the click |
| Hooks removed mid-typing | 9 of 9 trials stopped, 121 to 174 ms after the removal (limit 220 ms). At the test's fast pace that let 21 to 36 more characters through; at the manual test's pace it is about 8 to 12. |
| Hooks missing before typing | refused, nothing typed; typing worked again once they were back |
| Tests refuse the owner's folder | 3 of 3 refused; the owner's folder unchanged |
| Earlier checks: window change, focus move | 30 of 30 and 9 of 9 clean; the old path still leaks 4 characters in the diagnostic |
| Whole run | runs 8 and 10: 57 passed, 0 failed, 1 skipped, 2 diagnostics. Run 9: 56 passed, 1 failed (`snapshot_time`, see below) |

- **`snapshot_time` in run 9.** The median was 395 ms against a 300 ms target. Snapshots have been slower in every run since 17:32 (204 to 395 ms, against 92 to 104 ms in the earlier fix runs). The laptop's event log shows it came off mains power at 17:32:43, and every slow run is after that. The change does not touch snapshots, and its hooks do no work outside an operation beyond counting events. This points to power, not the code, but it has not been proved: the check should be repeated on mains.
- **Milestone 1 self-test:** 16 of 16 passed (`m1-after-watch-a`), on battery.
- **Unit tests:** 25 passed.
- **Manual test launcher:** started without its own data folder, it refused with exit code 5 and wrote nothing.

Problems found while building this, all fixed:

- Windows drops mouse events that change nothing (a move of zero, a wheel turn of zero) before the hooks. The first heartbeat used one, was never answered, and EsyPilot refused to type at all. That was safe, but useless. The mouse beat is now a move of one pixel and back.
- The first beat of an operation is now sent when it starts, so the first check 100 ms later has something to look for.
- Typing waits up to 0.5 s for the app to move the focus into the chosen field before refusing. One trial had refused because the app had not finished moving it.
- The focus-move test now checks where the focus really is afterwards. The call that moves it can time out while the app is busy, yet still move it.
- The tests now empty a field and wait until it reads back empty. Keys still queued from the leak diagnostic had arrived after one clear.

### Manual test, rebuilt

Run it with:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "D:\AI Projects\Projects\EsyPilot - Dodo\scripts\interrupt-test.ps1"
```

- Two calibration steps come first, with nothing typed. They record what the hooks see of the person: Shift and a click with EsyPilot's own box in front, then with the test window in front.
- Then three tests: press Shift, click, and move the mouse. Each is started with Enter, so no click on a box comes just before it.
- Each test allows up to three attempts, and every attempt is recorded with what the hooks saw.
- A test passes only if typing stops for that reason before the end, with at most one character after the stop, and the field holds exactly what was delivered.

## Third review fix: the rebuilt manual test failed

### What the owner's second run recorded (20 December 2026, 19:57–20:06)

Results: key press FAILED, click FAILED, mouse move passed. The result file is `runs\manual-interrupt-20261220-195727\result.json`.

- **Calibration, EsyPilot's box in front:** 0 key events, 2 button events (the click on OK), 95 pointer moves. The Shift press was not seen.
- **Calibration, test window in front for 8 s:** nothing at all. Neither hook was called once in those 8 seconds.
- **Key test:** in 3 attempts the Shift press was never seen. Attempts 1 and 2 typed all 2,000 characters. Attempt 3 was stopped by a click at 38.6 s, with 1,544 typed and none after the stop.
- **Click test:** in 3 attempts no click was seen, and all 2,000 characters were typed each time.
- **Move test:** attempt 1 saw no movement in 49.5 s of typing. Attempt 2 passed by its criteria, but its 20 pointer moves came 0.9 s in, before any character had been typed. It does not show that movement during typing stops it.
- **The hooks were healthy throughout:** each answered 459 to 466 heartbeats per attempt, and none was missed. Over all attempts, 15,544 characters were typed after input that should have stopped them. All went into the test window, the field matched exactly every time, and none came after a stop.
- **Ruled out: input classification.** No event was counted as sent by a program. The person's input did not arrive flagged as software input; it did not reach the hooks at all.

### Root cause, as far as it can be shown

On this PC, the person's real key presses, clicks and moves reach the apps but not EsyPilot's low-level hooks, at least while another program's window is in front. EsyPilot's own test signals and the helper program's input reach the hooks every time. So the heartbeat proved the hooks were installed and called, but not that they receive hardware input. That is the gap in D-033.

Two explanations fit, and the data cannot separate them:

- **Another program's hook.** A program whose hook passes hardware input on to the app without passing it down the chain of hooks. EsyType's hooks were checked in its source and pass everything on. Wispr Flow, also running, watches the keyboard globally, and its code cannot be checked.
- **Windows itself.** This preview build (10.0.26300), or its behaviour on battery, may withhold hardware input from the low-level hooks of programs that are not in front.

D-027 (keys that reached no hook while an EsyPilot window was in front) may have the same cause. The same weakness would also leave Esc twice unreliable.

### The fix (D-034)

- **Raw Input beside the hooks.** A hidden window on the hook thread receives Raw Input from every keyboard and mouse, even when EsyPilot is not in front. Windows reports which device each event came from. Any event from a real device stops typing, key presses and clicks at once. EsyPilot's own events, and other programs', come from no device. Raw Input is not part of the hooks' chain, so another program's hook cannot hide input from it unless it blocks the input entirely, and then no app gets it either.
- **The heartbeat covers it.** The heartbeat's key release now goes on through the hooks, so Raw Input answers it too. Every check needs three answers: keyboard hook, mouse hook and Raw Input. Before each operation EsyPilot registers Raw Input again and asks Windows to confirm it is delivered to its window for both the keyboard and the mouse. Otherwise it refuses to type or click.
- **Esc twice.** Esc presses from a real keyboard now reach Esc twice through Raw Input. Injected ones (the self-test's helper) still come through the hook, so no press counts twice.
- **Diagnostics.** Each run records what the hooks saw and what Raw Input saw, separately (counts only), and which program was in front when typing stopped or ended, and whether it runs elevated. The manual test also records EsyPilot's and the test window's privilege level, whether the laptop is on mains, and whether the Raw Input watch is registered. Attempt records no longer copy the typed text.

What it cannot do: prove the person's devices reach Windows. Only the manual test can. It also cannot prove the mouse half of Raw Input with a test signal, because the mouse beat is still swallowed by the hook so the pointer never moves. Windows' registration check covers that half.

Results on this build (`m2-raw-1` to `-5`):

| Check | Result |
|---|---|
| Helper's key, helper's click stop typing | 3 of 3 trials each in every run; at most 1 character after the stop |
| Hooks switched off mid-typing | 3 of 3 per run, stopped 152 to 192 ms after (limit 220 ms) |
| Raw Input switched off mid-typing | 3 of 3 per run, stopped 107 to 196 ms after (limit 220 ms) |
| Hooks off, or Raw Input off, before typing | refused, nothing typed; typing worked again once switched back on |
| Raw Input registered for keyboard and mouse | yes |
| Earlier checks (window change, focus move, data folder) | all pass |
| Milestone 1 self-test (`m1-after-raw-a`) | 16 of 16. Its Esc twice check uses a helper's injected keys, so it covers the hook path. Esc twice from a real keyboard, now through Raw Input, is still the open manual check |
| Unit tests | 26 passed, including the new `raw_input_from_a_device_is_always_the_person` |
| Whole run | `m2-raw-1` and the final clean build `m2-raw-5`: 60 passed, 0 failed, 1 skipped, 2 diagnostics. `m2-raw-2` to `-4`: one failure each, `apps_focus_window` (below) |

- **Raw Input works in the background.** It counted the helper program's key events while the test window was in front. Those events come from no device, so they are left to the hooks, as designed. It did not count the helper's injected click. Real devices take a different path in Windows, and only the manual test can show what it sees of them.
- **`apps_focus_window` is not caused by this change.** It failed in the runs between 20:50 and about 22:00 and passed again in the final run, because Windows refused to bring the test's first window to the front. Two comparisons showed this. With the Raw Input window switched off it still failed, in 2 of 2 runs. The previous build (7ae3687, built in a separate worktree) also failed now, though it passed this check three times at 18:47–18:59. So the failure comes from the PC's state since about 20:50, not from the code. The check relies on Windows letting a program in the background take the front, which Windows refuses under conditions EsyPilot cannot see. That is an open item for Milestone 4, when focusing a window becomes a real step.

### Next manual run

Run it twice with `scripts\interrupt-test.ps1`: once as usual, and once after quitting Wispr Flow (the owner quits it; EsyPilot does not close other programs). Comparing the two shows which explanation was right. The success criteria are unchanged. Still open for the owner: whether the move test should pass only once characters have started arriving.

### Status at a glance

| Fixed | Known limitations | Outstanding manual checks |
|---|---|---|
| Input the hooks did not count as the person's: anything not tagged as EsyPilot's now stops it, shown with a separate program (D-033) | The heartbeat proves the hooks and Raw Input are working, not that the person's devices reach Windows | Manual test: key press and click FAILED in both runs; the move test passed only before typing began. To run again twice with the Raw Input fix (D-034) |
| Real input that never reached the hooks: Raw Input now watches the devices themselves, and the heartbeat and start check cover it (D-034) | | |
| A hook Windows removes or that stops answering now stops automation within two heartbeats, and typing refuses to start without it | Any mouse movement or key release by the person, even an accidental one, now stops automation. That is by design. | |
| Tests now refuse to run without their own data folder | | Deleting the folder the failed test created (waits for the owner) |
| Typing leaking into a window that comes forward (above) | Typing works only where the app accepts characters sent straight to its field. The WinForms fixture does; some modern apps do not. Then EsyPilot stops after 8 characters with a clear message and does not fall back to the shared queue. It needs the field's text to be readable to tell. | Key press stops typing (`--interrupt-test`, test 1) |
| Typing continuing when the focus moves to another field | Key chords and clicks still go through the shared queue, checked by the hook. In theory one could still land in a window that came forward in that instant. Not seen, but the typing trial above shows the gap exists. | Click stops typing (`--interrupt-test`, test 2) |
| A fixture read before it had written its ready file (rare test failure, test code only) | Opening a file with its app not run for real; mixed DPI; Recent-list side effects; slight over-redaction (section 5) | Milestone 1: Esc twice with EsyPilot in front; Win+Alt+Space against the Start menu |
| | | Step 10, Outlook (waits for the owner) |

## Fourth review: the input diagnostic (21 December 2026)

The owner's run with the Raw Input fix (20 December, 22:23–22:48) failed all three tests. In all 9 attempts, none of EsyPilot's watchers saw any of the person's input. The heartbeat was answered throughout, and typing ran to the end every time. The hooks and Raw Input always agreed. The owner asked for no new detection mechanism and no speculative fix: first a diagnostic that shows where the input is lost. Nothing in it changes when automation stops, and the three tests and their success criteria are unchanged.

### What the manual test now records

- **Devices.** Every keyboard, mouse and other input device Windows reports (from Raw Input's device list), and whether Raw Input is delivered to EsyPilot for the keyboard and the mouse.
- **Input programs running.** A fixed list of names (Wispr Flow, EsyType, AutoHotkey, PowerToys, touchpad and mouse utilities, remote-control tools), with process counts. Nothing else about the person's programs. (Removed in the sixth review: EsyPilot looks for no other program by name.)
- **Touchpad setting.** The precision touchpad's sensitivity, which decides whether Windows ignores the touchpad just after typing.
- **Hook-order check, automatic.** Can another program's hook hide input from Raw Input? See below.
- **Five watching stages, nothing typed, 10 s each.** In each stage, the person moves the pointer, clicks, then presses Shift. The stages are:
  1. heartbeat off;
  2. heartbeat on;
  3. heartbeat without its key release;
  4. heartbeat without its pointer move;
  5. heartbeat on, using the external mouse.
- **A timeline for every calibration, stage and attempt**, from four kinds of watcher:
  - EsyPilot's keyboard and mouse hooks;
  - Raw Input, split into events with a device and events without one;
  - Windows' own state: whether Shift or a button is down and where the pointer is, checked every 10–16 ms;
  - the test window's own record of the input it received.

  Each summary says, per action, whether it reached EsyPilot, reached Windows but none of EsyPilot's watchers, or was seen by no one. It also says whether all three watchers still answer a heartbeat afterwards, and which program was in front. Keys are recorded only as Shift, Enter, Esc, Ctrl, Alt, Win or other, never which character. The full timelines go to `diagnostic.json` beside the results.

### Checked automatically before the owner runs it

- `diagnostic_witnesses_see_input` (passes): a separate program sends Shift and a click to the test window, and every watcher and witness sees both.
- `diagnostic_reads_devices_and_settings` (passes): 7 devices (2 keyboards, 1 mouse, which is the touchpad's mouse part: corrected in the sixth review), Raw Input delivered for both kinds, touchpad set to medium sensitivity.
- `hook_order_check` (recorded, no pass or fail): with another program's hook swallowing them, a marked key was hidden from Raw Input (0 of 3) as well as from EsyPilot's hook. Marked pointer moves still reached Raw Input (6 of 6). Without that hook, every watcher saw all of them.

### What this already shows

- **Correction to D-034.** On this PC, another program's keyboard hook can hide a key from Raw Input. D-034 assumed it could not. The mouse half holds: a hook cannot hide a pointer move from Raw Input. So any program with a keyboard hook could hide the person's keys from every watcher EsyPilot has, for example Wispr Flow (11 processes) or EsyType, both running. Raw Input still catches what goes around the hooks, but not what a hook swallows.
- **D-027 seen again.** While an EsyPilot window is in front, keys reach no program's keyboard hook. The automatic run first showed the keyboard hook not answering while EsyPilot's own window was in front. With the test window in front, it answered. Calibration 1 puts EsyPilot's own box in front, so its hook count of 0 keys is expected. Its Raw Input count of 0 keys is not.
- **The touchpad is not a mouse device to Raw Input.** Its moves and clicks arrive without a device. D-034 classes those as another program's input, so Raw Input never stops automation for the touchpad; only the hooks do (open item).

### Next manual run

Run `scripts\interrupt-test.ps1` twice: once as usual, and once after quitting Wispr Flow yourself. EsyPilot does not close other programs. Each run writes `result.json` and `diagnostic.json`. The five watching stages add about two minutes to the run.

## Fifth review: the three diagnostic runs (21 December 2026)

The owner ran the diagnostic three times, with the build from the fourth review (4f42513). The code, the three tests and their success criteria were not changed between or after the runs. A test passes only when typing stops because of the input it asks for, at most one character arrives after the stop, and the field holds exactly what was typed before it.

| Run | Folder (`D:\AI Projects\Tools\esypilot\runs\`) | Wispr Flow | Key | Click | Move |
|---|---|---|---|---|---|
| 1 | `manual-interrupt-20261221-010609` (started 01:06, boxes answered about 20:19–20:29) | running (12 processes) | FAILED | FAILED | FAILED |
| 2 | `manual-interrupt-20261221-203618` (20:36–20:48) | quit by the owner | passed (attempt 2 of 2) | passed (attempt 3 of 3) | passed (attempt 1) |
| 3 | `manual-interrupt-20261221-205138` (20:51–20:54) | running (12 processes) | passed (attempt 1) | passed (attempt 1) | passed (attempt 1) |

EsyType was running in all three. The external-mouse stage was answered in run 1 and skipped (Cancel) in runs 2 and 3. No external mouse was connected in any run (sixth review).

### Run 1: the input did not reach Windows

- Four of the nine attempts stopped, each on a pointer move, 0.1 to 7.2 ms after it, with at most one character after the stop. They failed because the key test and the click test were stopped by a move, not by the key or click they ask for.
- In the other five attempts and in all five watching stages, nothing saw the person's input: not EsyPilot's hooks or Raw Input, and not the independent witnesses either. In each of the three move attempts, Windows' own pointer position did not change for 50 seconds.
- Shift was never registered all run, not even by Windows' own key state or by the test window while it was in front. No click ever reached the test window: in calibration 2 the click took the test window out of the front, so it landed on another window.
- So the loss happened before Windows recorded the input, outside EsyPilot. Whether the input was given as asked could not be checked. Two things set run 1 apart: it stood open for about 19 hours overnight before the boxes were answered, and ChatGPT was the window in front after calibration 1. Neither is shown to matter.

### Runs 2 and 3: the stop works

| Run | Test | Stopped by | Noticed after | Characters after the stop | Field exact |
|---|---|---|---|---|---|
| 2 | Key | the person's Shift | 0.1 ms | 0 | yes |
| 2 | Click | the person's click | 1.1 ms | 0 | yes |
| 2 | Move | the person's pointer move | 1.2 ms | 1 | yes |
| 3 | Key | the person's Shift | 0.7 ms | 0 | yes |
| 3 | Click | the person's click | 0.1 ms | 0 | yes |
| 3 | Move | the person's pointer move | 0.3 ms | 0 | yes |

- Attempts that did not pass were not hidden failures of the stop. In run 2, key attempt 1 saw no input from anyone, and click attempts 1 and 2 were stopped by Shift, correctly reported as a key.
- Every Shift press in runs 2 and 3 was seen by all four: the keyboard hook, Raw Input with the keyboard named as its device, Windows' key state, and the test window.

### What the three runs show

- **Wispr Flow is not the cause.** It was suspected after run 2, the only run with it closed. Run 3, with it running again, passed every test on the first attempt.
- **D-034's keyboard half works where the hook cannot.** In run 3's calibration 1, an EsyPilot box was in front (the D-027 condition). The keyboard hook missed the person's Shift; Raw Input caught it, from the keyboard device, and so did Windows' key state.
- **The person's pointer reaches Raw Input without a device.** In every run, the person's moves and clicks arrived in Raw Input with no device named, so Raw Input counts them as another program's input. The mouse hook still sees them as hardware input, and every untagged event stops automation (D-033), so they stopped typing in every attempt where they reached Windows. It was the touchpad (sixth review).
- **The hook-order check gave the same answer in all three runs**: another program's keyboard hook that swallows a key hides it from Raw Input too. In these runs no running program did so.

### Small fix

The pass line read "passed on attempt of 3 attempts", without the attempt's number. It now reads "passed on attempt 3 of 3". Only the wording changed.

## Sixth review: mouse input reliability (21–25 December 2026)

The owner asked five questions about the mouse before deciding on D-033, D-034 and Milestone 2, and asked for the actual Windows behaviour first, with no new detection mechanism. Nothing below changes when automation stops. The tests and their success criteria are unchanged. Evidence comes from three sources:

- the owner's three diagnostic runs (fifth review), compared event by event;
- three new automatic checks and one new diagnostic in the automation test (runs `m2-mouse-1`, `m2-mouse-3` and `m2-mouse-4`, with the same answers in all three);
- a new manual mouse check, `scripts\mouse-check.ps1`, run by the owner on 25 December (`mouse-check-20261225-014914`).

### 1. Why Windows gives no device for the pointer

- **Observed.** Every Raw Input mouse event from the person had no device handle (`hDevice` 0): 1,927 in runs 1–3 and 3,532 in the mouse check. Their key events had the keyboard's handle.
- **Why: the input came from the built-in touchpad.** Microsoft's `RAWINPUTHEADER` reference says `hDevice` "can be zero if an input is received from a precision touchpad". Windows turns the touches into pointer movement itself and delivers that with no device.
- **Correction: there is no external mouse in any of these results.** Earlier versions of this report called `HID#GXT7863` an external Trust mouse and `HID#XMCCA001` the touchpad. Both were wrong. Windows' device records show that `GXT7863` is the laptop's own touchpad: vendor 27C6, wired inside the laptop (I2C), with one "HID-compliant mouse" part (`0x1004a`) and one "HID-compliant touch pad" part. `XMCCA001` is the laptop's radio (flight mode) control. The touchpad is the only mouse-class device Windows has any record of on this PC, connected or not, and the only one listed during all four manual runs.
- **So the mouse check's two "external mouse" rounds are touchpad input too.** They match the touchpad rounds: no device, and one event about every 7 ms. All four rounds count as touchpad rounds.
- **Not tested: a real external mouse.** By the same documentation its events should carry a device. Raw Input would then stop automation by itself, without the hook. That needs a USB or Bluetooth mouse to confirm.

### 2. Are the person's pointer events distinguishable from EsyPilot's?

- **Yes, by EsyPilot's tag, in both watchers.** New check `mouse_own_events_distinguishable` (passes): EsyPilot sends pointer moves carrying its tag, its heartbeat value, and nothing. Both the mouse hook and Raw Input record the value unchanged, and Raw Input classes them as EsyPilot's own, heartbeat, and another program's.
- **The person's events carry no tag.** In the hook, Windows also marks them as not sent by a program; EsyPilot's own are marked as sent. Confirmed on the person's own input in the mouse check: extra information 0 on all 3,538 hook events and all 3,532 Raw Input events, and none marked as sent by a program.
- **Limits.**
  - In Raw Input, the person's touchpad events and another program's untagged events look the same: no device, no tag. Only the hook tells them apart, by Windows' "sent by a program" mark.
  - The tag is a fixed number, not a secret. A program that sent input with the same number would be taken for EsyPilot. This was already true under D-033.

### 3. Does the mouse hook see physical clicks and movement every time?

Yes, in every recording, for the touchpad. The mouse hook is compared with Windows' own button state and pointer position, which are checked every 10–16 ms:

| | Runs 1–3: seen / missed by the hook | Mouse check: seen / missed by the hook |
|---|---|---|
| Button presses (Windows' button state) | 27 / 0 | 40 / 0 |
| Presses the test window received | 21 / 0 | 40 / 0 |
| Pointer position changes | 1,296 / 0 (see below) | 2,342 / 0 |

- **Run 1's one apparent miss is explained.** This report first counted one pointer change in run 1 as missed. The hook did see that move, 46.7 ms before the change showed; the comparison only looked back 40 ms.
- **The Raw Input moves with no hook move within 20 ms are explained.** There were 13 in runs 1–3 and 5 in the mouse check. In all 18, the hook had seen a move 20–70 ms earlier that Raw Input had not yet reported. They are the same moves, delivered late to Raw Input at the end of a movement. The first idea, reports with no movement in them, was wrong: all 5 recorded movements were real.
- **Raw Input is therefore sometimes later than the hook.** Pairing the moves in order, it is usually less than 1 ms behind, and at most 85 ms.
- **In the tests themselves**, every attempt in which the person's input reached Windows was stopped by the hook. That covers 4 of run 1's attempts and every passing attempt in runs 2 and 3.
- **Limits.** One PC, one touchpad, about 5,500 Raw Input events. In the mouse check the heartbeat ran but nothing was being typed.

### 4. What happens if the mouse hook goes while Raw Input keeps receiving unnamed events?

New check `watch_mouse_hook_lost_stops_typing` (passes, 3 of 3 trials) removes only the mouse hook while EsyPilot types. EsyPilot is not told, which is how Windows removes a hook that answers too slowly. The test then sends untagged pointer moves, which reach Raw Input with no device, as the person's do. They are sent by software and stand in for the person's.

- **Typing stopped with "could no longer confirm that it sees keyboard and mouse input".** All 3 trials in each of the three runs stopped within the limit of 220 ms, two heartbeats plus 20 ms. The first trial of each run stopped 194, 110 and 196 ms after the removal, with 40, 20 and 87 characters typed in between. The 87 was on mains power, where typing is faster. The field held exactly what was typed.
- **Raw Input did not stop it.** In the first run's first trial it received 16 of those untagged moves and counted them as another program's, which never stops typing. The heartbeat stopped it, because the mouse hook no longer answered.
- **So for the pointer, Raw Input does not stand in for the mouse hook.** If the hook goes, the person's pointer input is not acted on for up to about 200 ms, until the heartbeat notices. This is the same window as losing both hooks (`watch_lost_stops_typing`: 192, 115 and 195 ms; 43, 27 and 91 characters).
- **`watch_mouse_hook_missing_refuses_typing`** (passes): with the mouse hook missing at the start, EsyPilot refuses to type. With the hook back, typing works.

### 5. Does EsyPilot stop if mouse monitoring becomes unreliable?

| What goes wrong | What EsyPilot does | Evidence |
|---|---|---|
| A hook or Raw Input is missing when typing starts | Refuses to type | `watch_missing_refuses_typing`, `watch_raw_missing_refuses_typing`, `watch_mouse_hook_missing_refuses_typing` |
| A hook or Raw Input stops working during typing | Stops within two heartbeats, 110–196 ms in the recorded trials (limit 220 ms) | `watch_lost_stops_typing`, `watch_raw_lost_stops_typing`, `watch_mouse_hook_lost_stops_typing` |
| Another program's mouse hook, called before EsyPilot's, swallows the person's moves but lets the heartbeat through | **Did not stop** (fixed since, next section) | New diagnostic `mouse_swallowed_before_esypilots_hook` |

- **The gap, measured, the same in all three runs.** While EsyPilot typed, a helper standing in for another program installed its mouse hook and swallowed 10 marked pointer moves:
  - EsyPilot's mouse hook saw none;
  - Raw Input saw all 10, with no device, and counted them as another program's;
  - the heartbeat was answered throughout;
  - typing ran to the end, 2,000 of 2,000 characters.
- **No program on this PC was seen doing this.** In all four manual runs the hook saw everything the other watchers saw (question 3). The keyboard has the same gap, found in the fourth review.
- **Options.** None was built in this review, because each changes when automation stops. The owner has since chosen (a): see the next section.
  - (a) Under D-033's rule that anything not positively EsyPilot's must stop automation, also stop on Raw Input pointer events that carry no tag. The hook already stops for such events when it sees them, so this changes only the case where the hook did not. The recordings show no harmless event that would cause a false stop: every untagged pointer event in them was the person's. Because Raw Input can be late, a stop that depends on it alone could come up to about 85 ms after the movement.
  - (b) Stop only when Raw Input sees pointer movement the hook did not. This is a new detection mechanism, and it would have to wait out Raw Input's delay before it could tell a hidden move from a late one.
  - (c) Keep the current behaviour and record the gap as a known limit.

  Recommended: (a). It closes the measured gap with a rule D-033 already has, and adds no new watcher. The gap concerns the touchpad; an external mouse's events should already stop automation through Raw Input, once that is confirmed.

### Other changes in this round

- **Wispr Flow independence.** EsyPilot does not depend on Wispr Flow and never looks for it. The diagnostic's list of input programs it looked for by name (Wispr Flow, EsyType and others) is removed, with its entry in the manual test and in `diagnostic.json`. Nothing in EsyPilot names, detects or starts any other program to watch input: the hooks, Raw Input and the heartbeat are Windows' own. Wispr Flow appears in this report only as a condition of the earlier diagnostic runs; a run with it running and a run with it closed both passed. EsyPilot was not tested with it uninstalled; nothing in its code depends on it.
- **Recording.** The timelines now also keep each event's extra information, and for Raw Input pointer moves, the movement Windows reports. Only `mouse_own_events_distinguishable` also keeps EsyPilot's own tagged events and heartbeats.
- **A test switch** removes the mouse hook alone, without telling the rest of EsyPilot, for the checks in question 4. It is used only by the automation test.

### Automation test runs in this round

| Run | Result |
|---|---|
| `m2-mouse-1` (21 Dec) | 64 passed, 1 FAILED: `snapshot_time`, median 310 ms against a target under 300 |
| `m2-mouse-2` (21 Dec) | Not valid: the PC went to sleep during the run, and it never finished |
| `m2-mouse-3` (22 Dec) | 63 passed, 2 FAILED: `snapshot_time`, median 330 ms, and `apps_focus_window` |
| `m2-mouse-4` (25 Dec, mains power) | 64 passed, 1 FAILED: `apps_focus_window`. `snapshot_time` passed, median 86 ms |

- **No complete run in this round passed every check.** All the input, stopping and mouse checks passed in all three complete runs.
- **`snapshot_time`** measured about 95–110 ms in earlier runs. To see whether this round's change slowed it, the previous commit (fb55e66) and this build were timed in turn on 22 December: previous 228 and 189 ms, this build 166 and 129 ms. So the change is not the cause. The PC was on battery with its processor at about 1.0 of 3.2 GHz, and on mains power on 25 December the same build measured 86 ms. So running on battery is what made it slow. The target is unchanged: on battery the check can still fail.
- **`apps_focus_window`** is the intermittent failure already in the open items: Windows did not always let the test bring its windows to the front. It failed in two of the three complete runs.

### The manual mouse check

Run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\mouse-check.ps1`. Nothing is typed. It takes about 2 minutes: four stages of 15 seconds, in order touchpad, external mouse, touchpad, external mouse. In each stage you move the pointer over the test window, then click its grey area 10 times. The heartbeat runs as it does while typing.

It writes `result.json` and `diagnostic.json` to `runs\mouse-check-<time>`, in its own data folder. Per stage, it records:

- which device Raw Input named for each event;
- the extra information on the hook's and Raw Input's events;
- Raw Input's movement figures;
- how many presses and pointer changes the mouse hook missed, against Windows' state and the test window.

Nothing passes or fails.

## After the sixth review: untagged pointer events stop automation (25 December 2026)

The owner chose option (a). Raw Input pointer events (moves, clicks, wheel) with no device and no EsyPilot tag now stop automation, as the mouse hook already did for such events. The sixth review above is left as it was measured, before this change.

- **What changed.** `classify_raw` in `keyhook.rs` separates untagged pointer events (`Unnamed`) from untagged key events. The first now stop an open session. Key events are unchanged: the keyboard hook stops for them, and Raw Input stops for keys from a real keyboard.
- **The words.** Raw Input cannot tell a touchpad from another program, so when it alone sees the event the reason is neutral: "the mouse moved, so EsyPilot stopped".

### What the tests show

| Case | Before | Now |
|---|---|---|
| Another program's hook swallows the pointer moves, heartbeat still answered | Typed 2,000 of 2,000 characters | Stopped in all 12 trials (4 runs), at most 1 character after the stop |
| Mouse hook gone, untagged moves still arriving | Stopped by the heartbeat, 110–196 ms | Stopped by Raw Input: the first trial of each run took 0.2–1.2 ms, all 12 trials passed |
| Mouse hook gone, no pointer input | Not tested by itself | Stopped by the heartbeat, 105–195 ms in the first trial of each run (limit 220 ms), all 12 trials passed |

- The first case was a diagnostic and is now a pass or fail check, `mouse_moves_swallowed_by_another_hook_stop_typing`. The second is a new check, `mouse_hook_lost_unnamed_moves_stop_typing`. `watch_mouse_hook_lost_stops_typing` keeps its criterion but no longer sends pointer moves, because those would now stop typing before the heartbeat could.
- The moves in these checks are sent by software. The owner's own test on this build is below.

### A fault found and fixed on the way

In the first run, 1 of 3 trials of `keys_stop_on_other_input_click` failed. Typing stopped, 1 character after the click, but Raw Input had reported the click before the hook did, so the reason was the neutral one instead of "another program sent a mouse click". The hook does not always come first, as had been assumed. The hook's reason now replaces the neutral one, and a stopped session waits up to 20 ms for it. Nothing is sent during that wait. The check is unchanged, and passed all 9 trials in the next three runs. Those runs do not record how often Raw Input came first.

### Runs (mains power, without real apps)

| Run | Result |
|---|---|
| `m2-unnamed-1` | 65 passed, 2 FAILED: `keys_stop_on_other_input_click` (above) and `apps_focus_window` |
| `m2-unnamed-2`, `-3`, `-4` (with the fix) | 66 passed, 1 FAILED each: `apps_focus_window` |

`apps_focus_window` is the open item below. It failed in the same way before this change, but it has now failed in six runs in a row, so it is no longer only occasional. 27 unit tests pass.

### The owner's interruption test, repeated (25 December 2026)

Run `manual-interrupt-20261225-023530`, on this build, on mains power. The success criteria are unchanged. All three tests passed:

| Test | Result | Stopped after | Characters after the stop | Typing noticed after |
|---|---|---|---|---|
| Key press | Attempt 1 failed, attempt 2 passed | 48, then 24 characters | 0 | 0.8 ms, then 1.4 ms |
| Click | Passed on attempt 1 | 24 characters | 0 | 1.6 ms |
| Movement | Passed on attempt 1 | 20 characters | 0 | 0.4 ms |

- **Why the first key attempt failed.** Typing stopped as it should, but the field did not hold exactly the 48 characters EsyPilot sent. The test window's own record shows a click on it and then a full Enter press in it, about 2.4 s before that typing began, after the test had emptied the field. In the other attempts Enter went to the instruction box and only its release reached the test window. So the field most likely held an extra line break from that Enter. The field's content is not recorded, so this is the likely cause, not a proven one.
- **What this run does not show.** In all four attempts the hook saw the person's input and gave the reason. So the new stop, by Raw Input alone, was not exercised by hand. The evidence for it is the automatic checks above.

### Limits that remain

- A stop that depends on Raw Input alone can come up to about 85 ms after the movement (sixth review, question 3).
- Another program's keyboard hook can still hide keys from both watchers. That is not decided.
- A real external mouse is still untested.

## 1. What was built

| Part | Where | Notes |
|---|---|---|
| Window list | `automation/windows.rs` | Visible, uncloaked top-level windows with program and elevation; EsyPilot's own left out |
| Apps | `automation/apps.rs` | Start menu (Shell AppsFolder) and App Paths; launch, Store apps by app id; brought to the front |
| UI Automation worker pool | `automation/uia.rs` | MTA threads with connection (2 s) and transaction (5 s) timeouts and a deadline guard that replaces a stuck worker (at most 4 lost) |
| Snapshots | `automation/snapshot.rs` | One cached tree read, pruned to what matters (depth 25, 400 nodes), ids `e1…`; finding an element again by runtime id, then by selector; password values never read |
| Control tools | `automation/tools.rs` | Set text, press, switch, select, expand, focus, read, menus, focused control; each one finds its element again, passes the gate and reads back its effect |
| Risk gate and grants | `automation/tools.rs`, `automation/permits.rs`, `storage.rs` migration 2 | R2 words in English, French and German, Enter in messaging apps; an `Approval` that nothing in Milestone 2 can create; app and folder grants, default deny |
| Keyboard and mouse fallbacks | `automation/input.rs`, `keyhook.rs` | Text sent character by character straight to the focused field, checked before each one (review fix); chords and clicks tagged and checked by the hook as Windows delivers them; the person's own keys, clicks and wheel stop it at once (counts only); the pointer put back after a click |
| OCR | `automation/ocr.rs` | Windows.Media.Ocr on a PrintWindow picture of the target window only, doubled when small |
| Files | `automation/files.rs` | Search inside granted folders (bounded, never through junctions), Recent items, open with the default app; programs and scripts refused (D-032) |
| Developer inspector | `automation/inspect.rs` | `esypilot --inspect <process id or app id> <out.json>`; redacted (D-031) |
| Automation test | `automation/suite.rs`, `scripts/fixture/fixture.ps1`, `scripts/m2.sh` | `esypilot --automation-test <file> [--real-apps]`; `measure.ps1 -Mode automation-test [-RealApps]` |

Dependencies: none added. Only more features of the `windows` 0.62 crate already in the offline cache (the plan's list, plus `Win32_Storage_FileSystem` for reading shortcut targets). `schemars` tool schemas wait for the model (Milestone 3), since nothing consumes them yet.

## 2. Tests

The automation test (`measure.ps1 -Mode automation-test -RealApps`) ran three times on the step 11 build: **55 checks passed and 0 failed each time**, plus one diagnostic. After the review fix it has 56 checks and 2 diagnostics. It ran four times without real apps: 52 passed, 0 failed, 1 skipped (real apps) each time. The four real-app checks were not run again, because they type and click nothing. Everything runs on the test's own fixture window unless it says otherwise.

| Area | Checks | Result |
|---|---|---|
| Fixture | Starts, is found by the process id it reports, closes by itself | Pass |
| Windows | The fixture found by process; EsyPilot's own windows left out; a hidden window skipped | Pass (6 windows, 0 elevated) |
| Apps | Start menu count equals the Shell's (170, 62 Store), plus 50 from App Paths; "calculator" found; Calculator launched, in front, closed only when the test started it; windows brought forward | Pass |
| Hung apps | The fixture hangs (Windows agrees); the call gives "not responding" after 1504 ms with a 1 s deadline; a fresh worker answers in 94 ms; UI Automation's own timeout is mapped too; EsyPilot's window answered 93 of 93 pings, slowest 0 ms; lost workers finish | Pass |
| Snapshots | Every expected control (47 of 49 kept); disabled state, "Löschen" and read-only text read; the password never read; ids `e1…e47`; time; found again by runtime id, then by selector after a rebuild; "stale" when removed | Pass |
| Control tools | Set text with read-back (Unicode too); read-only, disabled and password refused; press with an expected change; switch on and off; radio and list selection; expand and collapse; menu File > Recent > Report.txt; focus and focused control; read text; a dialog opened and closed | Pass |
| Risk gate and grants | Send, Delete, Submit, Envoyer, Löschen, Senden refused with no effect; nothing works without the app granted | Pass |
| Keyboard and mouse | Unicode typed and read back; a chord then typing; line breaks; password and Enter on Send refused; typing stops when another window comes forward or the focus moves, and nothing reaches the other window or field (review fix); a click lands and the pointer returns; a click on Delete refused | Pass |
| OCR | Known text read, every line inside the window, the password never; a closed window refused | Pass (about 230 ms) |
| Files | Search inside the granted folder; outside, programs and scripts refused; missing file reported; Recent items read (counts only) | Pass |
| Inspector | Run as its own process: labels kept, the read-only text, title and list entries redacted, nothing of the content in the file; an unknown app id gives "not found" | Pass |
| Real File Explorer (step 9) | Its own window on its own folder: the three test files listed; closed alone, the shell and other Explorer windows untouched | Pass |
| Real Excel (step 9) | Its own instance (`/x /r`) on its own CSV: the ribbon and a cell read; quit by closing its window, other Excel processes untouched | Pass |

Unit tests: 24 pass (`cargo test --offline`), among them the risk classifier in three languages, the redaction, the file search through a junction, the grants and the input gate.

**Milestone 1 self-test.** On the final build it passed 16 of 16 twice in a row. In the twelve measurement runs below (chained in the background, both builds), "Esc twice" was skipped every time, on main as well: during the 960 ms gap another window took the foreground, and the helper then presses nothing rather than press into someone else's window. Its 120 ms half worked each time (1 stop, 4 key events). One run of main also failed "Dodo never takes focus" (8 losses); the same build passed the other five, and no run of Milestone 2 failed it.

## 3. Measurements

Both builds were measured the same way, alternating, six runs each: Milestone 1 from `main` (232735d), built in its own worktree and target folder, and the final Milestone 2 build. Each figure is the median of the six per-run medians, with the range of those medians. All processes of EsyPilot counted, WebView2 included.

| Phase | Build | CPU % of machine | Working set MB | Private MB |
|---|---|---|---|---|
| Idle, main window open | Milestone 1 | 0.63 (0.47 to 0.86) | 550 (540 to 562) | 262 (259 to 288) |
| | Milestone 2 | 0.39 (0.00 to 0.78) | 542 (535 to 564) | 259 (254 to 283) |
| Busy: cursor moving, Dodo listening | Milestone 1 | 3.34 (2.74 to 3.77) | 542 (536 to 564) | 256 (254 to 286) |
| | Milestone 2 | 3.08 (2.71 to 4.21) | 539 (532 to 546) | 254 (252 to 257) |
| Idle after busy | Milestone 1 | 0.35 (0.00 to 0.63) | 545 (538 to 574) | 258 (257 to 289) |
| | Milestone 2 | 0.39 (0.23 to 0.94) | 542 (533 to 549) | 256 (254 to 260) |
| Idle, main window closed | Milestone 1 | 0.00 (0.00 to 0.15) | 427 (415 to 458) | 183 (180 to 214) |
| | Milestone 2 | 0.04 (0.00 to 0.08) | 422 (416 to 432) | 181 (179 to 183) |

Idle CPU and memory are unchanged: the differences are inside the run-to-run spread. The 280 MB seen once after step 1 was that spread (main itself reaches 288). After three runs each, Milestone 2's busy CPU looked higher (4.18 against 3.14); three more runs each showed it was noise.

| Target | Result (three runs) |
|---|---|
| UI Automation adds no more than 15 MB private working set at idle | +0.5, +0.7 and +0.8 MB (EsyPilot's own process, before the first UI Automation call and after one snapshot and 5 s idle) |
| Fixture snapshot under 300 ms | Medians 103, 95 and 92 ms (range 87 to 143) |
| Explorer snapshot under 1 s | Medians 87, 88 and 86 ms (range 82 to 143), 98 elements kept of 124 |
| Excel snapshot (no target) | Medians 212, 208 and 177 ms (range 177 to 294), 351 kept of 382; window shown in 1.3 to 2.3 s |
| EsyPilot keeps answering while an app hangs | 93 of 93 pings answered, longest gap 0 ms |

In normal use none of this memory is spent: the engine is reachable only from the tests and the inspector (D-030), so EsyPilot never loads UI Automation on its own.

## 4. What was found along the way

- **Hung apps.** PowerShell's `Start-Sleep` keeps pumping messages, so the first "hang" was not one; the fixture now blocks its thread. A window's own title is answered by Windows, not by the app, so the hang probe reads the app's controls. UI Automation's own timeout comes back as `0x800705B4`, now mapped to "not responding".
- **Modal dialogs.** Pressing a button that opens a WinForms dialog held the UI Automation call until the dialog closed. Buttons that are real Windows buttons are now pressed with a posted click, others on a helper thread given 1.5 s.
- **Typing could leak into a window that came forward** (fixed after the owner's review, see the review section): keys put in Windows' shared queue go to whichever window is in front when they are delivered. Typing now sends each character straight to the focused field.
- **OCR and small text.** Windows OCR missed text under about 20 px, which is how DPI-unaware apps print at 192 dpi. Doubling the picture fixed it: every expected word, including the disabled button and "Löschen".
- **Redaction needed a second rule.** Real snapshots showed content in labels and ids: Explorer's Refresh button quotes the folder, Excel names automation ids after the file. Every content word is now masked wherever it is repeated. This hides a little too much (a word of the window title, such as "Excel", is masked in labels too), which is the safe side.
- **Explorer hides known extensions**, so file names are matched with or without them.
- **Windows' foreground lock** keeps a launched app's window behind; launching now brings it forward and says so.

## 5. Not verified

- **Stopping when the person presses a key or clicks**: the automation test cannot act as a person (its input is marked synthetic and ignored by design). The owner's manual test passed all three tests in runs 2 and 3 on 21 December; run 1 failed, with the input lost before Windows recorded it, cause unknown (fifth review).
- **Opening a file with its app** is not run for real: on this PC it would open a file in the owner's Notepad, browser or File Explorer. Its refusals are tested.
- **Real Outlook** (step 10).
- **Mixed DPI**: this PC has one screen.
- **Side effects of the real-app checks**: Excel and Explorer may add the test's file and folder (under `D:\AI Projects\Tools\esypilot\runs\`) to their Recent lists. Claude's shell sees a private copy of the registry, so this could not be checked.
- **Security software and synthetic input**: nothing flagged it on this PC.

## 5a. What the real-app checks opened (step 9)

The owner approved plan item 3 ("OK for the tests to open their own Excel instance and their own File Explorer window on a test folder") and then said "Build it, then Step 9" in reply to the question whether to start step 9 with real Excel and File Explorer. The test opened these itself; it never inspected a window that was already open.

- Six runs used `--real-apps`: three in step 9 (`m2-s9`, `m2-s9b` and `m2-s9c`, the two reruns after fixing the extension match and the redaction) and three in step 11 (`s11-auto-1` to `-3`, for the Explorer timing target). The step 11 runs relied on the step 9 approval; the owner was not asked again.
- Each run opened one File Explorer window (`explorer.exe <run folder>\explorer-test`, three test files) and one separate Excel process (`EXCEL.EXE /x /r <run folder>\excel-test.csv`). It read them, then closed only those: the Explorer window by a close message, Excel by closing its window, after which it ended by itself every time (never forced).
- Before each run no Excel process was running. In the step 11 runs one File Explorer window was already open; it was left alone and still open afterwards. Nothing was typed or clicked in either app.
- Every automation run, routine or not, also launches Calculator (step 3) and closes it only when the test started it.

## 6. Open items

- `apps_focus_window` depends on Windows letting a background program bring a window to the front. It failed for a stretch on 20 December, for the previous build as well as this one (third review fix), and in each of the last six complete runs (22–25 December). The focus tool needs a reliable, permitted way to come to the front before Milestone 4 uses it.

- Step 10: the Outlook spike, then its report (go, go with Graph, or rethink).
- The manual interruption test passed in runs 2 and 3 (21 December) and again on the current build (25 December). Run 1's lost input is unexplained: it never reached Windows, and whether it was given as asked could not be checked (fifth review).
- A real external mouse has not been tested: none has been connected to this PC (sixth review).
- `snapshot_time` misses its 300 ms target when the PC runs on battery at reduced processor speed (310 and 330 ms); on mains power it measured 86 ms (sixth review).
- A keyboard hook in another program can hide keys from Raw Input on this PC, against D-034's assumption (fourth review). No running program did so in the three runs; what EsyPilot should do if one does is not decided.
- Milestone 1 manual checks: Esc twice with EsyPilot in front, and Win+Alt+Space against the Start menu (`docs/testing/m1-manual-checks.md`).
- The approval card and the grant screens arrive with the agent (Milestone 4); until then nothing can approve an R2 action or grant an app.

## 7. Decisions

D-030, D-031 and D-032 were accepted with the plan. D-033 (only EsyPilot's own input is exempt; the input watch is proved by a heartbeat) and D-034 (Raw Input beside the hooks) come from the second and third review fixes; the owner accepted them with Milestone 2 on 25 December 2026.

## Appendix: test inventory

**Automation test** (`esypilot --automation-test <file> [--real-apps]`): 71 checks and 3 diagnostics, 74 entries in its result file (73 after the sixth review, 69 after the fourth review, 66 after the third review fix, 61 after the second, 56 after the first, 55 before it).

| Area | Checks |
|---|---|
| Fixture (2) | fixture_starts, fixture_closes |
| Memory (1) | uia_memory_at_idle |
| Windows (3) | windows_finds_fixture_by_process, windows_leaves_out_esypilot, windows_skips_hidden |
| Apps (5) | apps_match_start_menu, apps_find_by_name, apps_launch_store_app, apps_closes_what_it_started, apps_focus_window |
| UI Automation and hung apps (7) | uia_reads_a_window, fixture_hangs_on_request, uia_hung_app_times_out, uia_fresh_worker_serves_next_call, uia_own_timeout_on_hung_app, uia_esypilot_keeps_answering, uia_lost_workers_finish |
| Snapshots (7) | snapshot_has_every_control, snapshot_reads_state_and_text, snapshot_never_reads_passwords, snapshot_ids_in_order, snapshot_time, snapshot_finds_elements_again, snapshot_stale_when_gone |
| Control tools and gate (12) | tool_set_text_reads_back, tool_refuses_read_only_disabled_password, tool_invoke_verified, tool_toggle_verified, tool_select_verified, tool_expand_collapse_verified, tool_navigate_menu_verified, tool_focus_and_focused_control, tool_read_text, tool_consequential_refused_without_approval, tool_dialog_opens_and_closes, tool_needs_app_permission |
| Keyboard and mouse (8) | keys_type_unicode_reads_back, keys_chord_then_type, keys_type_line_breaks, keys_refuse_password_and_enter_on_send, keys_no_leak_when_window_changes, keys_no_leak_when_focus_moves, mouse_click_and_pointer_returns, mouse_refuses_consequential (the review fix replaced keys_stop_when_window_changes with the two no-leak checks) |
| Stopping and the input watch (12) | keys_stop_on_other_input_key, keys_stop_on_other_input_click, watch_lost_stops_typing, watch_missing_refuses_typing, watch_raw_lost_stops_typing, watch_raw_missing_refuses_typing, watch_mouse_hook_lost_stops_typing, watch_mouse_hook_missing_refuses_typing, mouse_hook_lost_unnamed_moves_stop_typing, mouse_moves_swallowed_by_another_hook_stop_typing, watch_raw_input_registered, mouse_own_events_distinguishable |
| Data isolation (1) | tests_refuse_the_persons_data_folder |
| Input diagnostic (2) | diagnostic_witnesses_see_input, diagnostic_reads_devices_and_settings |
| OCR (2) | ocr_reads_known_text, ocr_refuses_closed_window |
| Files (3) | files_search_in_granted_folder, files_refuse_outside_and_programs, files_recent_items_listed |
| Inspector (2) | inspector_redacts_content, inspector_unknown_target |
| Real apps, only with `--real-apps` (4) | real_explorer_snapshot, real_explorer_closed_only_its_window, real_excel_snapshot, real_excel_quit_only_its_instance |
| Diagnostics, no pass or fail (3) | diag_person_input_during_test, diag_leak_without_gate (the old typing path, counted only, to show the root cause), hook_order_check |

A routine run leaves out the 4 real-app checks and records one `real_apps` entry marked skipped ("not requested"): 67 checks, 1 skipped, 3 diagnostics, 71 entries. The last run in which every check passed was m2-diag-6 (21 Dec, 62 checks, before the sixth review); the sixth review and the section after it list what failed since. `--real-apps` has not been run again since.

**Manual interruption test** (`scripts\interrupt-test.ps1`, run by the owner): environment, input_devices, touchpad_settings, hook_order_check, calibration_with_esypilot_box_in_front, calibration_with_test_window_in_front, watch_heartbeat_off, watch_heartbeat_on, watch_heartbeat_without_key_release, watch_heartbeat_without_pointer_move, watch_heartbeat_on_external_mouse (records, no pass or fail), manual_key_stops_typing, manual_click_stops_typing, manual_move_stops_typing. Timelines in `diagnostic.json`.

**Manual mouse check** (`scripts\mouse-check.ps1`, run by the owner; sixth review): input_devices, touchpad_settings, round_1_touchpad, round_1_external_mouse, round_2_touchpad, round_2_external_mouse, touchpad_both_rounds, external_mouse_both_rounds. Records only. Timelines in `diagnostic.json`.

**Milestone 1 self-test** (`esypilot --self-test <file>`): 16 checks and 1 diagnostic (diag_esc_with_esypilot_in_front), unchanged from Milestone 1.

**Unit tests** (`cargo test --offline`): 27.
