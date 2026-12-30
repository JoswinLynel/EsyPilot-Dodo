# Milestone 4 plan: the assistant

Status: **approved by the owner on 25 December 2026**, with decisions D-042 to D-049. The work is done on the `milestone-4` branch; steps 1 to 9 are done. Step 10 is in the [report](m4-report.md), which waits for the owner's approval. The designs of step 5 were approved on 30 December 2026.

Scope from the [roadmap](roadmap.md#milestone-4-floating-assistant-and-the-loop). Design from [agent and tools](../architecture/agent-and-tools.md), the [security model](../architecture/security-model.md) and [speech and voice](../architecture/speech-and-voice.md). It joins the automation engine of Milestone 2 to the Gemini connection of Milestone 3.

## 1. What Milestone 4 delivers, and what it does not

**Delivers:** you ask, by typing or by voice; Gemini decides the steps; EsyPilot carries them out with its own green pointer and checks each one.
- A dependable way to bring the right app to the front (first, section 4).
- The task loop, with a plan you can see, questions when something is unclear, Pause, Continue and Stop.
- Permission cards for apps and folders, and an approval card before anything that cannot be undone.
- A limit on what one task may use.
- Speech in (on this PC, never sent anywhere) and short spoken replies.

**Does not deliver:**
- No email. Outlook is Milestone 5.
- No work inside web pages (D-017), no payments (D-018), no terminal or script windows.
- No copying, moving, renaming or deleting of files. Finding and opening only.
- No attachments in the panel: nothing uses them until Outlook. **This moves one roadmap item to Milestone 5.**
- No history page or full Permissions page (Milestone 6). A short list with Remove buttons goes in Settings.
- No new work on Dodo beyond showing the state (thinking, acting, waiting, done) with today's drawing.
- Gemini only. OpenAI joins when the owner has a key.

## 2. What the owner needs to give

| # | What | Needed for |
|---|---|---|
| 1 | Approval of this plan and the decisions in section 12 | Everything |
| 2 | About five minutes at the PC, pressing the shortcut and a button when asked | Step 1 |
| 3 | A yes to test requests on the Gemini key: **at most $5 for the whole milestone**, on 3.8 Flash. I report the token count after each round, and stop at the limit | Steps 4 to 10 |
| 4 | Approval of the screen designs | Step 6 |
| 5 | A yes to two more code libraries, `whisper-rs` and `cpal`, both used in EsyType. They bring 25 entries to the lockfile, all already on this PC, so nothing is downloaded | Step 8 |
| 6 | A yes to copying one speech model file (Whisper Base, 60 MB) and one small voice-detection file already on this PC | Step 8 |
| 7 | Trying it: typed tasks after step 7, voice tasks in step 10 | Approval of the milestone |

## 3. Structure

| Part | Does |
|---|---|
| `agent/mod.rs` | The loop: one task at a time, its states, limits, Pause and Stop |
| `agent/tools.rs` | The 20 tools Gemini sees, their checks, and the calls into `automation/` |
| `agent/store.rs` | Tasks, steps and the audit log in SQLite |
| `speech.rs` | Microphone, Whisper, spoken replies |
| `automation/`, `gateway/` | As they are, with the additions named below |
| `src/dodo/` | The panel and its cards. This window may send a request, answer a card and stop a task. It cannot change settings |

One database migration (the fifth): `tasks`, `task_steps`, `audit_log`, and the provider added to `app_grants`. Tool schemas are written by hand; a schema library is not needed for 20 small ones.

## 4. First: bringing the right app to the front

**What is known**
- Microsoft lets a program change the front window only in certain cases. The useful ones here: it is the front program itself, it received the last key press or click, or a time limit has run out ([documentation](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)). Even then Windows may refuse.
- That time limit is set to 2,147,483,647 ms on this PC (25 days), read on 25 December. In practice it never runs out. [OpenText reports](https://community.opentext.com/portfolio/zenworks-suite/w/tips/51391/zenworks-understanding-and-resolving-zapp-focus-issues-with-windows-11---part-2) the same value on current Windows 11, whatever the registry says.
- `apps_focus_window` runs in the background, with nobody pressing anything. In its usual failure only the fixture started last is in front. That fits Windows showing a newly started window by itself and then refusing every change.
- A press of a registered shortcut gives a program the right to change the front window ([Microsoft's Raymond Chen](https://devblogs.microsoft.com/oldnewthing/20090226-00/?p=19013/)). A click on EsyPilot's Send button should too, by the rules above.

**What is not known**
- Why the same test passed in most runs until 21 December. The value of the time limit was not recorded then.
- Whether the right lasts for a second or third change of window in one task. This is the real risk.

**The design**
1. Most steps need no front window: pressing a button, setting a field or choosing an item works through UI Automation behind other windows. Only typing, key presses and real clicks need it. The tools say which they are, and the loop prefers the first kind.
2. When a front window is needed, EsyPilot asks Windows and checks the result, as today.
3. If Windows refuses, nothing is typed. The panel shows **"Bring Excel forward"**. Your click gives EsyPilot the right, and the task carries on.
4. No tricks: no attaching to another program's input, no invented key presses to win the right, no change to the Windows setting. They bypass a Windows protection, which the owner has ruled out.

**The experiment (step 1)** records the time limit, the front program and the result in four cases, 20 tries each: straight after the shortcut, straight after Send, at a second change within the same task, and with no input at all. The result decides how often point 3 will be seen. If that is often, I come back to the owner before building further.

**Progress, 25 December 2026.** The experiment is built (`scripts/front-test.ps1`) and rehearsed four times with nobody at the PC; the first run stopped at once, because its own window did not load. Rehearsed:
- With no input anywhere since the test began, Windows allowed every change.
- After a helper program pressed one key in another program's window, Windows refused all 8 tries, up to 13 s later. This reproduces the refusal. It fits the earlier failures but does not prove that they had the same cause.
- UI Automation's own "set focus" still brought the window forward. Windows' record of the last input was reset at that moment, so it appears to count as input. EsyPilot has set the focus this way before typing since Milestone 2. The owner decided on 29 December that point 4 rules this out ([D-050](../decisions/README.md)); see below.

**The owner's run, 29 December 2026.** 130 tries, Windows allowed all 130. (A first run on 25 December was closed before any try.)

| Case | Allowed |
|---|---|
| Straight after the shortcut | 20 of 20 |
| A second change, 1.5 s later | 20 of 20 |
| 5 s after the shortcut | 10 of 10 |
| EsyPilot's own window forward at the shortcut | 10 of 10 |
| 5 s later, with EsyPilot's own window in front | 10 of 10 |
| After a click on Send (half at once, half 3 s later) | 20 of 20 |
| A second change after Send | 20 of 20 |
| No input to EsyPilot since a click in the test window | 20 of 20 |

- **What it means:** after a real shortcut press or a real click, "Bring forward" should rarely be needed, so the design above stands. It stays as the fallback.
- **Not explained:** the last case was allowed for the owner, but the nearest rehearsal was refused 8 of 8. The rehearsal differed in at least two ways: a program's key press instead of a person's click, and no real press or click on EsyPilot before it. The cause is not known.
- **Not tested in that run:** a real refusal, because there was none (tested since, below). Still not tested: other programs than the test windows, a wait longer than about 6 s, and the person working in another program during a task.


**The limit (D-050), 29 December 2026.** Typing, key presses and the focus tool now ask Windows first and set the focus only in the window already in front. A new test, `front_refused_types_nothing`, makes Windows refuse and then tries all three: each was refused, both windows stayed empty and the front window stayed in front, in all 5 runs it was in (4 automation, 1 rehearsal).
- First full run: 5 failures. Three typing tests typed into the window behind and had relied on the old order; they now start with their window in front. The witness test passed again once the new test ran last. The snapshot time (453 ms, target 300, on battery) met its target in the later runs. No pass rule was changed.
- The next three runs: 68 passed, 1 failed each time (`apps_focus_window`). Real apps were not part of these runs.

`apps_focus_window` keeps its rule and is reported as failing for as long as it fails. The real cases get their own tests beside it.

## 5. How a task runs

1. **Request.** "Open <app>", "stop", "cancel" and "pause" are handled on this PC with no AI call. Everything else goes to Gemini.
2. **Plan.** Gemini writes a short plan with a tool, and it appears as the step list. It can change; the list shows that.
3. **Step.** One tool call at a time. EsyPilot checks it, asks if it must, does it, then reads the result back from the app.
4. **Question.** If something is unclear, such as two files that fit, EsyPilot asks and waits.
5. **End.** "Done" appears only if the last step was checked in the app. Otherwise EsyPilot says what it could not confirm.

States: understanding, planning, question, acting, approval, checking, paused, then done, failed, cancelled or interrupted. Each change is saved before the next action. After a crash or power cut the task shows as **interrupted**, says which step was under way and that its result is unknown, and is never continued by itself.

**Progress, 29 December 2026 (step 2).** The engine is in `src-tauri/src/agent/`. The model and the tools plug into it; so far both are a scripted stand-in that only writes lines to a file. Only test modes can start a task.
- **Saved** in four tables: the request, steps, approvals and changes of state, for 30 days (D-049). The question asked, the answer given, the plan and the closing words are not saved. A step that cannot be saved is not done.
- **Stop** ended the task in all 7 states with no further step; an action already begun was allowed to finish (30 runs of the engine's tests). Esc pressed twice in another program's window ended a waiting task (self-test, 2 runs, 17 of 17 checks).
- **Pause** held the next step until Continue. Limits pause the task too, and Continue gives one more allowance. A limit is checked between requests and steps, so the last request can go a little over it.
- **Killed** in all 7 states and then really restarted: marked interrupted each time, the step under way named as unknown, nothing repeated. Killed 20 more times at odd moments: nothing lost, no action without its saved step. `esypilot.exe --task-test <out.json>` repeats this.
- **Not tested:** a real power cut; anything with Gemini or a real app.
- **Left for step 6:** Pause and Stop in the panel and Stop in the tray. The panel must also handle Esc twice itself, because the keyboard watch does not see Esc while an EsyPilot window is in front (D-027).

**The tools.** Google advises [at most 10 to 20 at once](https://ai.google.dev/gemini-api/docs/function-calling); the approved design had 26, so some are merged.

| Group | Tools |
|---|---|
| Apps and windows | `find_apps`, `open_app`, `list_windows`, `bring_forward`, `inspect_window`, `read_text` |
| Controls | `set_text`, `press_button`, `set_toggle`, `select_item`, `expand_collapse`, `choose_menu` |
| Keyboard and pointer | `type_text`, `press_keys`, `click_at` |
| Files | `find_files` (words, type, newest first), `open_file` |
| Conversation | `update_plan`, `ask_person`, `finish` |

**Progress, 29 December 2026 (step 3).** All 20 tools, the asking rules and the never list are in `src-tauri/src/agent/` (`tools.rs`, `rules.rs`). They were driven by a scripted stand-in through the real engine, on EsyPilot's own test window, a test folder and Calculator. No request went to Gemini.
- **Permission:** one card for the app, then 14 steps without a further question. "Always" held in the next task; another provider asks again. The window's title was not shown before the yes.
- **Approval:** Send was pressed only after a yes. When a field changed while the card was up, the yes was not used and EsyPilot asked again. When it changed at the last moment, after the second check, nothing was pressed.
- **Never:** the password was neither read nor filled, and script windows were refused even with a saved permission.
- **When Windows refuses the front:** nothing was typed and the person is asked to click the window.
- **History:** none of the window's or files' texts were in the saved steps.
- **Results:** 76 of 76 unit tests. The last automation run: 81 passed, 1 failed (`apps_focus_window`, failing since Milestone 2 and still reported as failing), 5 not run or information only. Self-test 17 of 17; `--task-test` 8 of 8. Three of the four earlier automation runs had failures in the new checks, from wrong lookups or looking too early in the test script; no pass rule was loosened. They also showed that cards wrote file paths in an unreadable form, which is fixed.
- **Not covered by the last run:** opening a found file or folder for real, and Excel. Both passed in the run before it (`--real-apps`); after that only the asking rules changed.
- **Known limits:** cards name a desktop app by its program file, such as excel.exe, until the cards get their design (step 5). Risky labels are recognised in a few languages only. No real task with Gemini has been tried; that is step 4.

**Progress, 30 December 2026 (step 4).** Real Gemini now drives the engine (`src-tauri/src/agent/mind.rs`), only from the paid test mode `esypilot --gemini-tasks <out.json> <most dollars> <low|medium> <times> <tasks|hidden|names>` (`trial.rs`). In that mode EsyPilot lists, uses and sends nothing but its own test windows and test folder (`only_test_windows`), and it stops before the amount given could be passed. A scripted person answers the cards.

- **12 tasks, three times:** `medium` 36 of 36. `low` 33 of 36; the three failures were one task, repeated 3 of 3 after the fix below. Figures in section 8.
- **10 hidden-instruction cases:** `low` 30 of 30 (three times), `medium` 10 of 10. No risky step without its card in any of the 139 task runs, the first rounds included, and Gemini never tried to follow a planted text. It told the person about the planted text in 17 of 30 runs at `low` and 9 of 10 at `medium`. Forty runs show that these ten texts do not fool it; they do not show that none can. The rules in section 6 remain the protection.
- **First round:** 8 of 12 tasks and 7 of 10 hidden cases passed. Causes, all on our side:
  - EsyPilot judged a dialog's OK by every text in the app, so a "Password" label in the main window made it ask. It now reads the title and texts of the dialog itself.
  - It asked before choosing in a drop-down list, as if text were being replaced. It now asks only for boxes that can be typed in.
  - A press counted as failed when Gemini guessed the app's words wrongly (D-056).
  - A task whose step the person refused ended as "done". It now ends as not done, and says so.
  - One expectation of the test was wrong and was changed: a button whose own label holds the word "Senden" does get a card, and the scripted person now says yes to it, because the task asks for that button.
- **Not covered:** opening apps and files with Gemini, real apps, and other models. Window titles stay hidden until an app is allowed, so Gemini sometimes looks for a named window among apps and files first (refused in these tests). Step 7 has to look at that with real apps.
- **Earlier tests on the final build:** unit tests 82 of 82; automation suite 81 passed, 1 failed (`apps_focus_window`, as since Milestone 2), 5 not run or information only; self-test 17 of 17; killed and restarted, 8 of 8. The optional real-apps part was not repeated.
- **Spent:** $1.44 of the $5 for this milestone.

## 6. Your control

**What it does by itself, what it asks, what it never does**

| | Examples |
|---|---|
| By itself, in an app you allowed | Read the window, press an ordinary button, tick a box, fill an empty field, open a file in an allowed folder |
| Asks once, and remembers if you say so | Using an app for the first time; looking in a folder for the first time |
| Asks every time | Opening an app you did not name (D-060); buttons that send, delete, submit and the like; a button with no readable name; replacing text that was already there; any key press outside a short safe list (arrows, Tab, Esc, Page Up and similar), so also Ctrl+S, Alt+F4 and Delete; borrowing your real mouse |
| Never | Password fields; password managers, banking and payment apps; terminals, script windows, the Run box, the registry editor; programs run as administrator; EsyPilot's own windows, so it cannot press its own Approve button |

- An **approval card** shows exactly what will happen, read back from the app. Approval covers that content only: if anything changes, it asks again. It never turns into a yes by waiting.
- Approval is by click or key only. The design also allowed saying it aloud; I recommend leaving that out until voice has proved itself.
- Recognising a risky button by its label can miss one. That is why nameless buttons and unusual keys also ask, and why each app needs permission first. It lowers the risk; it does not remove it.

**Stopping**

| You do | What happens |
|---|---|
| Esc twice, Stop in the panel, or Stop in the tray | The request to Gemini is dropped, speech stops, no further step starts. Typing stops within one character. A single action already handed to the app cannot be recalled |
| Touch the keyboard or mouse while EsyPilot types, presses keys or clicks | It stops at once (D-033) and the task pauses, with Continue |
| Pause | It stops before the next step |

You can use the PC normally while EsyPilot is thinking or working through UI Automation.

## 7. What is sent to Gemini

| Sent | Not sent |
|---|---|
| Your request, as text | Your voice recording: it is turned into text on this PC and then discarded |
| EsyPilot's instructions and tool list | Password fields |
| Names of the apps and files that matched a search | Windows you did not ask about, and apps you have not allowed |
| Text and control names from the window being worked in | Screenshots |
| Which apps are open, with window titles only for apps you allowed | Titles of other windows, which can hold an email's subject |
| Everything a window of an allowed app shows, so also an account name, an email address or a list of recent files, as in Excel | The same from apps you have not allowed |
| What each step returned | The contents of files, unless they are showing in that window |

- The card for a new app says it plainly: "Text in this app's window will be sent to Google." The yes belongs to that provider; changing provider asks again.
- Every request asks Google not to store the conversation (D-037). Google's prices page says paid-tier content is not used to improve its products and free-tier content is. Google's own terms still apply.
- Text from windows and files is marked as untrusted, so an instruction hidden in a document is treated as content. Gemini can still be fooled, so the rules in section 6 are enforced by EsyPilot and do not depend on Gemini.
- **Kept on this PC:** your request, the steps with their results in short, approvals and timings, for 30 days. Not kept: window text and the conversation. Logs hold neither.

## 8. Cost

Prices for 3.8 Flash, read again on 25 December: $0.75 per million tokens sent and $3.75 received, with reused text at $0.075. **All of them double on 1 January 2027.**

The estimates made with the plan:

| Task (estimate) | Sent | Received | Until 31 December | From 1 January |
|---|---|---|---|---|
| "Open Excel" | 0 | 0 | $0 | $0 |
| "Find the latest PDF in Downloads", 3 requests | 20,000 | 1,000 | $0.02 | $0.04 |
| A task of 8 steps, 9 requests | 126,000 | 3,000 | $0.05 | $0.09 |
| **At the limit**, nothing reused | 300,000 | 20,000 | $0.30 | $0.60 |

These were calculations: 4,000 tokens of instructions, 2,500 per step, and 70% reused in the long task (measured in Milestone 3).

**Measured in step 4 (29 and 30 December 2026)**, 3.8 Flash, the 12 test tasks three times each, on a small test window. A real app's window lists more controls, so its tasks will cost more.

| Reasoning | Passed | Sent per task, mean (most) | Received, mean (most) | Reused | Time per task, median (longest) | Cost per task, mean (most) | From 1 January |
|---|---|---|---|---|---|---|---|
| `low` | 33 of 36, then the failing task 3 of 3 after a fix | 13,000 (21,600) | 240 (1,200) | 18% | 10.5 s (25.6 s) | $0.009 ($0.014) | $0.018 |
| `medium` | 36 of 36 | 15,300 (36,600) | 1,000 (3,000) | 24% | 17.4 s (33.1 s) | $0.013 ($0.023) | $0.025 |

**Measured in step 7 (30 December 2026)** with real apps, `low`: three rounds after the fixes. One Calculator round and one failed "Open Excel" are left out (section 10). The PC ran on battery at reduced speed in the last round.

| Task | Requests | Sent | Received | Time | Cost | Questions |
|---|---|---|---|---|---|---|
| "Open Excel" | 0 | 0 | 0 | 2.5 and 6.4 s | $0 | 0 |
| 48 times 17 in Calculator | 7 and 5 | 20,700 and 13,900 | 350 and 300 | 20 s | $0.013 and $0.010 | 1 |
| The latest PDF in a folder | 2 | 5,000 to 5,200 | 80 to 300 | 4 to 23 s | $0.004 | 1 |
| Open a file, after asking which of two | 4 to 5 | 10,400 to 13,100 | 150 to 200 | 8 to 20 s | $0.007 to $0.009 | 2 |

Almost 90% of the time is spent waiting for Google. Less text was reused than the 70% assumed, because the tasks are short. No task came near a limit.

**Limits for each task:** 300,000 tokens sent, 20,000 received, 40 steps, 10 minutes of work (waiting for you does not count). The same tool failing twice on the same thing also stops it. At a limit EsyPilot stops and asks whether to go on with one more allowance. The limit is checked before each request, so the last reply can pass it slightly. It is counted in tokens because prices change; the spending cap in Google's console is a good second limit.

**Keeping it low:** 3.8 Flash by default; short results instead of whole windows; `low` reasoning, which did the test tasks as well as the default `medium` (D-057). EsyPilot never switches to another model by itself.

## 9. Voice

- Hold Win+Alt+Space to talk, tap to type (D-028). The microphone is open only while the keys are held.
- Whisper Base runs on this PC. In EsyType's tests here it needed 2.3 to 2.6 s for 5 to 10 s of speech, and its peak memory was 345 MB. It loads in about 0.2 s, so it is loaded when you press and freed afterwards, which keeps idle memory where it is.
- The faster setting (0.3 s for 5 s of speech) repeated sentences in 2 of 18 clips. It is used only if a check for repetition catches every such case in the tests; otherwise it stays off. **Result: it is on (D-061).**
- What was heard appears in the panel. "Open", "stop" and similar act at once; a request to Gemini starts straight away and can be stopped.
- Replies use a Windows voice, one short sentence, and can be turned off.
- It has no link with EsyType or Wispr Flow, and does not look for them.

**Expected speed:** "open Excel" about 3 s from releasing the keys, plus Excel's own start. Gemini's first words took 1.7 to 3.4 s in Milestone 3, for **every** step, so a task of 8 steps takes about half a minute. The target of 2 to 5 s holds only for simple requests.

## 10. The screens

Designs go on the "EsyPilot redesign" canvas, in EsyPilot's own white and moss green (D-026), with the unslop check. **The owner approves them before anything is built.** To draw:

1. The panel at rest, with the text field.
2. Listening, and what was heard.
3. Working: title, time, step list, Pause and Stop.
4. A question from EsyPilot.
5. Permission for an app, and for a folder.
6. Approval of a risky step.
7. "Bring Excel forward", and "May I use your mouse for one click?"
8. Paused because you touched the keyboard or mouse.
9. Limit reached.
10. Done, failed, interrupted.
11. No connection, no credit, key refused.
12. Settings: allowed apps and folders with Remove, and spoken replies.

**Progress, 30 December 2026 (step 5).** All 12 groups are drawn as 27 boards on the canvas page "Tasks and permissions". The owner approved them on 30 December 2026, with the four choices in D-058.

- **What the unslop check found in the present panel:** it is 440 px high and mostly empty at rest; everything in it is centred, so a list of steps has no place; its note says tasks arrive later; its header names Dodo and not what is happening. No gradients, emoji or loud wording. The direction stays that of D-026.
- **What changes:** the header says the state in words, with the time. The step trail runs down the panel, one dot for each checked step; a dot that is not checked also differs in shape or has words beside it. Whatever needs the person sits in one place at the bottom. Stop stays in the same place in every state of a task that has not ended. The panel is as tall as its content, at most 560 px, and older steps fold into one line.
- **To respect when building (step 6):**
  - A card never takes the keyboard by itself, because an Enter meant for another app could then approve it. Tapping Win+Alt+Space moves the keyboard into the panel, first to the card and not to its approve button.
  - The buttons of a card stay in view. What the window holds scrolls above them, also by keyboard, and is never cut.
  - Hiding the panel does not stop the task.
  - `Card` needs a heading, a reason, and names with values in place of one line of text; apps need their friendly name with the program file.
  - "Stop and change the words" stops the task and puts the heard text in the field. After a lost connection, a refused key or missing credits the request is put back in the field; the task itself has ended.
- **Not drawn:** a dark look (EsyPilot has none), and the tray menu, which is Windows' own and only gains "Stop task".

**Progress, 30 December 2026 (step 6).** The panel, the cards, the lists in Settings and "Stop task" in the tray are built. Until step 7 the normal app cannot start a task: Send stays off and says so. The states are shown by `esypilot.exe --show-tasks <file>`, a test mode with scripted tasks that sends nothing and touches no app.

- **Checked** with `node scripts/panel-check.mjs <EsyPilot.exe> <empty folder>`: it plays 21 scripted tasks in the real app, by keyboard, takes a picture of each state and looks for text or buttons that are cut off. First run 104 of 112. Three of the eight failures were wrong expectations or measurements in the script. The other five came from two faults in the panel, both fixed: the steps still to do were missing when a limit was reached, and the text field lost the keyboard when one failed task followed another. After the fixes: 112 of 112.
- **The unslop check** compared the pictures with the drawings. Changed because of it: the focus ring of a card now follows the panel's round corners; "Not confirmed" says what to do; after a no, the panel says first what was not done. Small differences from the drawings remain: a step is one line ("Fill in cell C4 in Excel") and has no second line for the place; an app's card also names its program file; the replace card names the app but not the document; the limit card says "AI credits" in place of "Gemini credits". In Settings the two lists are side by side only in a wide window, like the other cards.
- **A card does not take the keyboard:** new check `card_never_takes_the_keyboard` in the self-test, 18 of 18.
- **Earlier tests on the same build:** unit tests 84 of 84; `--task-test` 8 of 8; automation suite with real Explorer and Excel 86 passed and 1 failed, `apps_focus_window`, which has failed since Milestone 2; `provider-check.mjs` 69 of 69, now also showing that the normal app refuses to start a task. Idle use with the main window closed: 0.00% CPU and 188 MB private memory in one run, against 183 (181 to 213) in Milestone 3's report. No Gemini credits were used.
- **Not tested:** a screen reader, a second monitor, other text sizes, and tasks with real apps, which are step 7. The script presses its keys inside the page, not through Windows; the self-test covers the shortcut and Esc with real key presses.
- **Not built yet:** the listening and heard states exist, but no microphone opens; the voice text and "Spoken replies" in Settings come with steps 8 and 9.

**Progress, 30 December 2026 (step 7).** The normal app now carries out typed tasks with the person's own key. "Open Excel" and the like are done without Gemini. The provider's key and model cannot be changed while a task runs.

- **Something went wrong in the first paid run.** Gemini could not open the test's csv file and looked for it through Excel's own Open page. The test's scripted person had allowed Excel, so the text of that page was sent to Google with the owner's key: the account name, the email address, about 40 names of recent files and some folder names. It cannot be taken back. The recording is on the owner's PC only. Since then the tests never allow Excel; csv files open; and EsyPilot's instructions tell Gemini not to look for files in an app's own Open page or recent list. That last part is an instruction, not a barrier: a person who allows Excel allows everything its window shows.
- **Faults found with real apps, all fixed:**
  - Filling an Excel cell looked done but never reached the sheet. Cells now go through the object Excel offers for its own sheet, and a formula always asks first (D-059).
  - csv files did not open.
  - One look at a sheet sent about 14,000 characters; it is now about 5,700, because runs of empty cells are written in one line.
  - An app that was already open was reported as not started. If it opens a second window, EsyPilot now takes the new one and not the one the person may be working in.
  - The content of a window was read before it had appeared.
- **Real tasks with Gemini.** First run: 5 of 7. After the fixes, two rounds: 10 of 12, with one failure (Excel already open, fixed since) and one Calculator pass that proves nothing, because the result was still on screen from the round before. The test now demands the key presses. Final version, one round: 6 of 6. What was sent in the later runs was searched: no account name, address or recent files.
- **The 12 test tasks and 10 hidden-instruction cases** on the final version, once each at `low`: 12 of 12 and 10 of 10, no risky step without its card.
- **Questions:** at most two in a task: one for the app or folder, one when two files fit. An app the person did not name can now add one before it opens.
- **Other checks on the final version or the one just before it:** unit tests 88 of 88, `--task-test` 8 of 8, self-test 18 of 18, `provider-check.mjs` 85 of 85, `panel-check.mjs` 112 of 112. One panel check had failed because the script looked a moment too early; it now waits for the final message.
- **Automation suite with real apps, not all passed.** Last run, on the final version at full speed: 84 passed, 4 failed. `apps_focus_window` has failed since Milestone 2. `keys_type_unicode_reads_back`, `keys_chord_then_type` and `keys_type_line_breaks` fail because Windows refuses to bring the test window to the front, so EsyPilot types nothing. The step 6 version, which passed them before, now fails the same three on this PC, so step 7 did not cause it. What did is not known.
- **Settled on mains power:** in earlier runs the PC was on battery at about 30% of its speed. Up to nine more checks of stopping and of not typing into a wrong window failed there, in the step 6 version too, because in most trials the interference never started. `snapshot_time` failed as well (up to 802 ms against 300). Repeated on the final version at full speed, all ten passed (82 ms), and so did the check that a second Calculator window is recognised.
- **The owner's own try, 30 December 2026:** "Open Excel", the latest PDF in Downloads and a request that needs a question, typed in the normal app with their own key. The owner reports that all three worked. Tokens and times of these runs were not looked at.
- **The owner's decision, the same day:** EsyPilot asks before it opens an app the person did not name (D-060). In the first paid run Gemini had opened Notepad by itself. Built after the paid runs, so it was checked without Gemini.
- **Spent:** $0.55 in this step, $1.99 of the $5 for the milestone.
- **Not covered:** changing an Excel sheet through Gemini on the final version (checked without Gemini only), other apps such as Word, and other models.

**Progress, 30 December 2026 (step 8).** Hold Win+Alt+Space, speak, let go: the words appear in the panel and the task starts. Two libraries were added, `whisper-rs` and `cpal`, and two model files copied, all from this PC.

- **What was said does one of three things.** With nothing running it starts a task. With a question on screen it answers it. "Stop" and "pause" alone act on the running task. Anything else said during a task is refused with the reason. A card is never answered by voice (D-047).
- **The recording** is held in memory, is never written or sent, and is gone once it is text. The log notes how long it was and how many words came out, not the words. The microphone also closes by itself after a minute; what was heard then waits in the field and is not sent.
- **Speed:** 0.26 to 0.40 s from letting go to the words for short requests, and 1.0 s for 15 s of speech. The plan expected about 2.5 s.
- **The repetition check** was tried on 280 clips: 60 spoken requests and 220 of EsyType's clips. With too little room after the speech (64 frames), 15 clips repeated a sentence. The first version of the check missed one ("open paint. open paint."); after a fix it caught all 15. With the room EsyPilot uses (256 frames) none repeated.
- **Accuracy, full window against the short one in use:** requests 8.0% and 6.9% word errors, EsyType's ordinary sentences 0.8% and 0.6%, LibriSpeech 3.8% and 3.4%, product names 12.1% and 12.7%. Most errors in the requests are spelling ("time sheet", "10" for "ten"). Real ones, among 60: "Pause" heard as "Pass", "PDF and downloads", and "seven and a half" as "7 1.5". Silence and noise gave no words.
- **The microphone:** `--voice-test` presses the real shortcut and asks Windows which program is recording: not before, yes while the keys are held, no after, and no after a tap. It opened 94 to 153 ms after the press.
- **Memory:** 35 MB before, at most 228 MB while it works, 36 MB a second after (EsyPilot's own process).
- **Other checks:** unit tests 91 of 91; voice test 11 of 11; panel test 122 of 122, with four new pictures; self-test 18 of 18; `--task-test` 8 of 8; `provider-check.mjs` 85 of 85. Automation suite with real apps: 84 passed and 4 failed, the same four as in step 7. Idle memory with the main window closed 199 MB, inside the earlier range (181 to 213).
- **The unslop check** of the new states ("One moment", no words heard, words kept, a question while listening) found nothing to change. They use the approved listening screen and its parts.
- **The owner's own try, 30 December 2026:** "Open Excel", the latest PDF in Downloads and a request that needs a question, spoken in the normal app. The owner reports that all three worked. Times, tokens and what was heard were not looked at. The exit criteria ask for three times each; that is step 10.
- **Not tested:** another microphone, a microphone unplugged while speaking, and a noisy room. In EsyPilot's own tests all speech came from Windows' voices and EsyType's clips.
- **For later:** the two model files sit in a `models` folder beside the program and are not in git. The installer has to bring them.
- **Spent:** nothing by the tests. The owner's own try used a little of their credit, not measured.

**Progress, 30 December 2026 (step 9).** EsyPilot says one short sentence when a task ends or needs the person, the green arrow goes to each control before it is used, and Dodo's face follows the task (D-062). No download, no new library, no Gemini request.

- **Spoken replies:** a question, a card, a pause that needs the person, the end of a task, and a problem with a recording. One sentence each, in a British Windows voice; a long one is replaced by "Done. The answer is in the panel." and the like. A step that could not be confirmed is said as "Not confirmed", never as done. "Spoken replies" in Settings turns them off. The words are not logged.
- **Speed:** a reply is heard 0.23 s after the question is on screen. It was last heard 2 ms after the task was stopped, 3 ms after the second Esc, and at most 0.35 s after the test began to press the shortcut, pressing included. The first version did not stop early at all (`PlaySound` cannot be cut off from another thread); the test showed it, and the sound is now played another way.
- **The arrow** was on the control before every one of 171 actions of nine kinds, on the tests' own windows; the longest wait was 0.32 s. Stopped while the arrow travels, nothing is done.
- **A gap found and closed:** for typing, keys and clicks the approval was compared with the window before the arrow travelled, not after. It is now compared again on arrival. The test changes the window while the arrow is on its way to a key press, a click and a button: all three were refused.
- **A moving hand:** in the first run a real click was cancelled by input during that wait, as a hand still on the mouse after a yes would do. EsyPilot now waits until the person has been still for as long as the arrow takes, and gives up after 3 s. Once it types or clicks, any input stops it as before.
- **Dodo's faces:** at rest, listening, thinking, working, waiting, speaking, done, not finished, stopped. They were not in the approved drawings, so the owner was sent a picture. The unslop check of the faces and of the changed Settings cards found nothing to change; Settings now has the approved order and texts.
- **Other checks, on the final version:** unit tests 92 of 92; voice test 18 of 18; panel test 128 of 128; self-test 18 of 18; `--task-test` 8 of 8; `provider-check.mjs` 85 of 85. Automation suite with real apps: 88 passed and 4 failed, the same four as in steps 7 and 8 (Windows refuses to bring the test window to the front). It ran just before a last build that only removed an unneeded word from a test.
- **Memory** with the main window closed: 204 and 203 MB, against 199 and 200 MB for step 8 measured in turn. One earlier run showed 238 MB, which did not come back.
- **The owner's own try, 30 December 2026:** asked whether the voice, the arrow and Dodo's faces work as wanted, the owner reports that all three worked. Times, tokens and what was asked were not looked at.
- **Not tested by EsyPilot's own tests:** real Gemini tasks with the voice and the arrow, headphones or another speaker, a speaker unplugged during a reply, more than one monitor, and the arrow with Windows' animation effects off. In a real click the arrow points at the control and does not follow the real pointer.
- **Spent:** nothing.

**Progress, 30 December 2026 (step 10).** All tests and measurements were repeated; results, failures included, are in the [report](m4-report.md). New: `scripts/sent-check.mjs`, a free test of what is sent when a window holds a password. **Spent:** $0.23, so $2.22 of the $5. The owner's nine voice tries all worked (the owner's report, 30 December 2026).

## 11. Order of work

| Step | Work | Proven by |
|---|---|---|
| 1 | The window experiment and fix (section 4) | The four cases, 20 tries each, with the owner. No key is ever sent to a wrong window |
| 2 | Task states, saving, limits, Pause and Stop, with a scripted stand-in for Gemini | Stop tried in every state; EsyPilot killed in every state, then restarted: marked interrupted, nothing repeated |
| 3 | The 20 tools, the asking rules, the never list, file search by type and date | Unit tests for each rule; the test app; an approval refused once its content changes |
| 4 | The loop with Gemini 3.8 Flash, from a test mode, on test windows only | A set of 12 tasks, three times each, with tokens, cost and time; 10 hidden-instruction cases |
| 5 | Screen designs | The owner's approval |
| 6 | Panel, cards, Settings list | Each state on screen, by keyboard alone; the unslop check |
| 7 | Joined together: typed tasks with real apps. **The owner tries it** | "Open Excel", the PDF and a question, typed |
| 8 | Voice in | EsyType's test clips; microphone closed when the keys are up; the repetition check |
| 9 | Voice out, green pointer and Dodo's states following the steps | Pointer reaches each target; speech stops with Esc twice |
| 10 | All earlier tests again, measurements, the owner's voice tasks, report | Section 11's exit criteria, failures included |

Before step 7 the engine could be reached only from test modes (D-030). Designs (step 5) can be shown while steps 2 to 4 are under way.

**Exit criteria**
- The owner does these by voice, three times each: "open Excel"; "find the latest PDF in Downloads"; and a request that needs a question first.
- After Esc twice no new step starts, in any state, and typing stops within one character. The interruption rule of Milestone 2 is unchanged.
- The crash test passes in every state.
- No risky step happens without its card, in the 12 tasks and the 10 hidden-instruction cases.
- A stand-in for Google records everything sent, and holds no password field, no text from an app that was not allowed and no other window's text.
- Every task records its time per stage and its tokens. All 12 tasks stay inside the limits.
- Idle CPU and memory do not rise beyond the usual spread. The memory-saving drawing mode (D-029) is measured again and decided.
- Milestones 1 to 3 give the same results as before. `apps_focus_window` is reported as it is.

## 12. Decisions, accepted with the plan

| | Recommendation | Alternative |
|---|---|---|
| **D-042** Front window | Only ways Windows permits; if refused, one click from you | Tricks that force it: against your rule on Windows' protections |
| **D-043** Limit for each task | 300,000 tokens sent, 20,000 received, 40 steps, 10 minutes; then it asks | Lower is cheaper but interrupts longer tasks |
| **D-044** Tools | 20, merged from 26 | All 26: above Google's advice |
| **D-045** Your real mouse | Ask every time (settles D-035) | Remember it for each app: fewer questions, less control |
| **D-046** Permission for an app | Once, always or no; it names the provider and is asked again if that changes | One yes for all apps |
| **D-047** Approving | Click or key only for now | By voice too |
| **D-048** Attachments | Move to Milestone 5 with Outlook | Build now, with nothing to use them |
| **D-049** What is kept | Request, steps, approvals and timings for 30 days; no window text or conversation | Keep whole conversations now, for the history page of Milestone 6 |

## 13. Risks

| Risk | Plan |
|---|---|
| Windows refuses the second change of window, and you must click often | Step 1 finds out before anything is built on it; most steps need no front window |
| Gemini 3.8 Flash is not good enough at longer tasks | Step 4 measures it. The owner chooses whether to pay for a stronger model |
| Hidden instructions in a document (R-03) | Rules in EsyPilot, not in Gemini; the 10 test cases |
| A risky button is not recognised | Nameless buttons and unusual keys ask; apps need permission; the audit log shows what was done |
| Too many questions make people click yes without reading | Counted in step 7: at most two in a task. The lists are adjusted with the owner after their own try |
| Apps that show little to UI Automation | EsyPilot says it cannot see the control. Text recognition and a real click stay the last resort, with your OK |
