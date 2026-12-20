# Milestone 1: manual checks for the owner

Two things the self-test cannot prove, because it can only send keys from software: real Esc presses with an EsyPilot window in front, and the Start menu with the default shortcut. About five minutes.

## Is it safe?

Yes. In Milestone 1, Esc twice only closes Dodo's panel, hides the agent cursor and shows "Stopped" for about a second. EsyPilot has no tasks yet, so nothing can be sent, deleted or changed. Esc in a blank Notepad does nothing.

## Before you start

1. Quit any EsyPilot that is running (tray icon, Quit EsyPilot).
2. Start EsyPilot yourself, **not from Claude**: double-click `D:\AI Projects\Tools\esypilot\target\release\esypilot.exe` in File Explorer. Claude's own shell runs programs in a private sandbox, which may be part of what the self-test saw (decision D-027).
3. Open Notepad with a new blank page.

How to tell it worked: Dodo's mouth goes flat and the capsule or panel says "Stopped" for a second. Each stop also adds a line `Esc twice: stop requested` to today's log. To see the last lines of the log, run:

```powershell
Get-Content "$env:LOCALAPPDATA\EsyAI\EsyPilot\logs\esypilot-$(Get-Date -Format yyyy-MM-dd).log" -Tail 5
```

## The checks

| # | Do this | Expected |
|---|---|---|
| 1 | Click in Notepad. Press Esc twice quickly. | Stopped. This is the case the self-test covers; it is the control. |
| 2 | Click an empty part of the EsyPilot window (Home page). Press Esc twice quickly. | Stopped. **This is the open question.** |
| 3 | Click Dodo to open the panel, so its text box has the cursor. Press Esc twice quickly. | The panel closes and Dodo says Stopped. |
| 4 | Click in Notepad. Press Esc, wait two seconds, press Esc again. | Nothing happens: presses further apart than about half a second are not "twice". |
| 5 | Click in Notepad. Hold Win+Alt+Space for a second, then let go. | Dodo looks like it is listening while held, then goes back to rest. The Start menu does not open when you let go. |
| 6 | Tap Win+Alt+Space. | Dodo's panel opens with the text box ready to type. Close it with its X. |

Tell Claude the result of each row. If row 2 or 3 fails, Esc twice still works while EsyPilot acts in your other apps (row 1), which is what it is for, but the gap is recorded and fixed before tasks arrive in Milestone 5.
