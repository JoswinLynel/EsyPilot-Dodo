# Windows automation strategy

Status: proposed in Milestone 0. Facts marked "EsyType" were learned the hard way in EsyType on this PC.

## 1. Order of preference

The owner's order, with the concrete technology for each tier:

| Tier | Mechanism | Used for | Available on the dev PC |
|---|---|---|---|
| 1 | Native interfaces | Excel and Word object models (COM), Shell APIs for files and apps, app activation for Store apps, Microsoft Graph (later, with consent) | Excel and Word COM: yes (Office Home and Student 2021). Outlook COM: **no** (only new Outlook installed) |
| 2 | UI Automation | Reading and acting on controls through patterns: Invoke, Value, Selection, ExpandCollapse, Text, Toggle, focus | Yes |
| 3 | Keyboard | Shortcuts and text entry with `SendInput` (Unicode), only into a verified foreground target | Yes |
| 4 | Mouse | `SendInput` clicks at a control's rectangle when no pattern works | Yes |
| 5 | OCR | `Windows.Media.Ocr` (built into Windows, local, no download) on a capture of the target window | Yes |
| 6 | Vision model | A screenshot sent to the chosen provider, only with the person's permission for that task | Depends on model |

The engine reports which tier each step used, so weak apps show up in diagnostics and in the step log.

## 2. Finding and launching applications

- **Installed apps:** enumerate `shell:AppsFolder`, which is what the Start menu shows: desktop apps and Store (MSIX) apps, each with an app user model id. Add `App Paths` from the registry for executables that are not on Start. Cache the list and rescan on a miss.
- **Launch:** desktop apps through `ShellExecuteEx`; Store apps (new Outlook is one) through `IApplicationActivationManager` with their app id. Never through a command line built from model output.
- **Running apps and windows:** `EnumWindows` with the window's process id and image path, skipping cloaked windows (`DwmGetWindowAttribute`). **Never list desktop windows through UI Automation's root element:** it hangs when any app is not responding (EsyType).
- **Ready:** after launch, wait for the app's main window by process, then for an adapter-defined landmark in its accessibility tree (for Outlook, the "New mail" button). Store apps often run under a different process than the one launched; match by app id.

## 3. UI Automation engine rules

- `CUIAutomation8` through the `windows` crate, on dedicated multithreaded-apartment worker threads, never on a window thread. Our own windows are excluded from targets by process id.
- Connection and transaction timeouts set on every client (`IUIAutomation2`), as EsyType's `caret.rs` does. A hung app returns a timeout, not a frozen EsyPilot.
- **Cache requests** fetch a subtree's properties in one cross-process call (name, control type, automation id, class, rectangle, enabled, offscreen, focus, password flag, supported patterns). Walking a tree property by property is slow.
- Snapshot budgets: a depth limit and a node limit per snapshot; the model gets a pruned view.
- **WebView2 and Chromium trees appear only after the first query**, so lookups retry briefly (EsyType). New Outlook, Teams and many modern apps are WebView2 or Electron.
- Elements get short ids per task (`e12`) mapped to a selector: window (process and handle), then automation id, then name and control type, then index path. A stale element is found again by its selector before an action, and the action fails as `Stale` if that is ambiguous.
- Waiting is polling with backoff and a deadline in Milestone 2. UI Automation event handlers come later, only where polling is measurably too slow.

## 4. Acting and verifying

| Action | First choice | Fallback | Verification |
|---|---|---|---|
| Set text | ValuePattern `SetValue` | Focus, then Unicode `SendInput` | Read back through Value or Text pattern |
| Press a button | InvokePattern | Keyboard (Enter/Space on the focused control), then a click at the control | The expected change: a window, a state, an element appearing or disappearing |
| Toggle | TogglePattern | Click | Read the toggle state |
| Select | SelectionItemPattern | Keyboard navigation | Read the selection |
| Menu | ExpandCollapse then Invoke | Alt-key navigation | The menu item's result |

- Before every keystroke or click the engine checks that the foreground window is the expected one (handle and process). If the person switched windows, the step stops. EsyType found that Windows refuses focus to background programs once the person touches another window.
- Text is never entered through the clipboard: the person's clipboard stays theirs, and clipboard tools read it (EsyType: a program on the owner's PC reads the clipboard on Ctrl+V).
- Password fields (UIA `IsPassword`) are never typed into and never read.

## 5. The person's own input

- A low-level keyboard and mouse hook notices input that did not come from EsyPilot (the injected flag is not set). In "drive" mode, the person's own input pauses the agent, as Freefall does; in normal mode it pauses only when it lands in the window being automated.
- Mouse fallback moves the real pointer, because Windows has no reliable way to click without it. The engine says so in the step log, and returns the pointer to where it was. That is the only time the Windows pointer moves; the secondary cursor is a separate window. It needs the person's OK, and is refused without it (D-035).

## 6. Limits to state plainly

- **Elevated windows** (run as administrator) cannot be read or driven by a normal process (Windows' integrity levels). EsyPilot detects them and says so. It never asks for administrator rights to get round this.
- The lock screen, UAC prompts and other secure-desktop screens are unreachable, by design.
- Apps with no accessibility tree (games, some custom-drawn apps, remote-desktop windows) fall to OCR or vision, which are slower and less certain; results there are marked as such.
- Chrome 136 and later refuse DevTools control of the normal profile, so browsers are driven only through UI Automation in the first release. Reliable web automation needs a browser extension, a later milestone.

## 7. App adapters in the first release

| App | Interface | Status after Milestone 0 |
|---|---|---|
| New Outlook (MSIX, WebView2) | UI Automation; Microsoft Graph optional later | Feasibility spike planned for Milestone 2: read-only inspection of the compose window with the owner present |
| Classic Outlook | Outlook Object Model (COM) | Not installed here, so it cannot be tested; built only when a test machine with classic Outlook exists |
| Excel, Word | COM object models | Available here; Excel adapter after Outlook |
| File Explorer and files | Shell APIs, known folders, recent items | Milestone 2 |

Each adapter provides: detect, launch, ready landmark, task-level tools, verification, and risk overrides.

## 8. Testing automation safely

Automated tests drive only windows the test itself created: a fixture app built for the purpose (WinForms through PowerShell, as EsyType's `target-window.ps1` does, so no new SDK is needed). Tests never select a window by title alone, never type into the owner's apps, and never stop processes they did not start (EsyType: Windows 11 Notepad is one shared process holding the owner's tabs; a title match once typed into the owner's ChatGPT draft). Real-app runs, such as Outlook, happen only with the owner's permission, a test mailbox and the owner present. See the [testing strategy](../testing/strategy.md).
