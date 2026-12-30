# Dodo, the conversation panel and the secondary cursor

Status: proposed in Milestone 0. Visual direction is in [design direction](../design/direction.md); this document is the engineering.

## 1. What each part is

| Part | Window | Driven by | Can it act on the OS? |
|---|---|---|---|
| Dodo (character) | `dodo`, small transparent WebView2 | Assistant state events and its own idle scheduler | No |
| Conversation panel | Same `dodo` window, expands from Dodo | Conversation and task events | No; it sends requests and approvals to Rust |
| Compact capsule | Same `dodo` window, when Dodo is off | Assistant state events | No |
| Secondary cursor | `cursor`, native layered window drawn by Rust | The execution engine's action events only | No |

The agent works with all of them closed or crashed. The person can always reach it through the shortcut, the tray icon and the main window.

## 2. The `dodo` window

- Transparent, undecorated, always on top, not in the taskbar, no shadow; created from Rust like EsyType's recording pill (`transparent`, `focusable(false)`, `WS_EX_NOACTIVATE`), so showing Dodo never steals focus from the person's work.
- **Sized to its content.** At rest it is only as big as Dodo, so its transparent margin is tiny and no click-through tricks are needed. When the panel opens, the window grows upward and becomes focusable so the person can type; when it closes, it shrinks and goes back to not taking focus.
- **Position:** bottom right of the primary monitor's work area (above the taskbar), draggable, remembered per monitor. It steps aside when the agent's target is underneath it.
- **Out of the way:** hidden while a full-screen app, a game or a presentation is in front (`SHQueryUserNotificationState`), and excluded from screen capture (`WDA_EXCLUDEFROMCAPTURE`) so it never appears in screenshots the agent takes for OCR.

### The panel

Anchored to Dodo, at most about 380 by 520 px. From top to bottom: the current task's title, time and Stop; the step list with timings (the pattern from the owner's Freefall references); the conversation; an approval card when one is pending; the input row (text field, microphone, attach). Esc closes it; Tab order is top to bottom; everything is reachable without a mouse. Drag and drop of files onto Dodo or the panel attaches them.

## 3. Rendering

**Canvas 2D sprite sheets and our own small state machine in TypeScript. No animation library.**

| Option | Verdict |
|---|---|
| Canvas 2D with WebP sprite sheets | Chosen. Matches the soft, rendered look of the owner's references, which vector tools cannot reproduce; one `drawImage` per frame; frame rate under our control; no dependency |
| Lottie | Vector only, so it cannot carry the soft clay look; the player is sizeable and complex files cost CPU |
| Rive | Strong runtime with state machines built in, but vector art and its own editor pipeline; reconsider only if the owner chooses a flat vector Dodo |
| WebGL or 3D engine | Too heavy for an always-on character on an integrated-GPU laptop |

Frame rates: 12 fps for idle activities, 24 fps for state changes and talking. Between idle activities Dodo holds a still frame, so the window draws nothing most of the time. Animation pauses entirely when hidden, on battery saver, or when a full-screen app is in front.

## 4. The animation state machine

Two layers, and the agent always wins:

1. **Assistant state** (from Rust): idle, listening, thinking, planning, working, speaking, waiting for approval, paused, error, done. Each has an enter animation, a loop or hold, and an exit back to neutral.
2. **Idle scheduler**, active only in the idle state after a quiet period: picks the next activity by weight and the person's frequency setting (sleeping, football, drinking water, sitting and looking around, playing with its cat, stretching, relaxing), plays it once through, returns to neutral.

Built so far (Milestone 4, step 9): faces for at rest, listening, thinking, working, waiting for the person, speaking, done, not finished and stopped, drawn in code on the placeholder character; the panel and the capsule show the same ones. The activities of the idle scheduler wait for D-011.

Every animation starts and ends on the neutral pose, so any state can interrupt any idle activity at the next frame without a visual jump. Reduced motion (Windows "Animation effects" off) replaces loops with still poses; the state is still shown by the pose and by text in the panel and capsule. Screen readers get the state as a live text update.

## 5. Character packs

Characters are data, so new characters and animation packs need no code:

```
characters/dodo/
  pack.json
  body.webp  eyes.webp  accessories/hat.webp  ...
```

```json
{
  "id": "dodo", "name": "Dodo", "version": 1,
  "frame": { "width": 160, "height": 160 }, "anchor": [80, 150],
  "layers": ["shadow", "body", "eyes", "accessory"],
  "tintable": ["body"],
  "animations": {
    "neutral":  { "frames": [0], "fps": 1 },
    "sleep":    { "sheet": "body.webp", "row": 3, "frames": 24, "fps": 12, "kind": "idle", "weight": 3 },
    "listen":   { "sheet": "body.webp", "row": 8, "frames": 12, "fps": 24, "kind": "state", "loop": true }
  },
  "accessorySlots": { "head": "per-frame anchors in anchors.json" }
}
```

Packs are validated on load against a schema; a broken pack falls back to the built-in one and is reported in diagnostics.

## 6. Customisation scope

Rendered characters make customisation expensive: every accessory has to sit right on every frame of every animation, and every colourway has to be drawn or tinted. A layered pack (body tinted at load, eyes and accessories as separate layers placed by per-frame anchor points) keeps it manageable, but the art work still multiplies.

Proposed for the first release: size, position, visibility, idle frequency, sound effects on or off, three or four colourways (body tint), and at most two accessories. Personality as a setting changes only wording and idle weights. More accessories and characters arrive as packs later. Owner decision D-011.

## 7. The secondary cursor

- A native window created by Rust: layered, click-through, topmost, never activated, not in the taskbar or Alt+Tab, excluded from capture. Drawn with `UpdateLayeredWindow` from a few pre-rendered frames of the owner's arrow (pointing right, hot spot at the tip). Moved with `SetWindowPos`. No WebView, so it costs almost nothing and cannot be slowed by the panel.
- **Driven only by the engine.** `ActionEvent::Started { rect }` moves it to the target (180 to 400 ms ease along a slight curve) and the action waits until it is there (D-062). `Finished` gives a small push forward if the action succeeded and a short shake if not. It leaves when the task ends, is paused or stopped, or asks a question. With Windows' animation effects off it jumps and does not push or shake.
- With the mouse fallback it points at the control that is clicked; the click itself is the real pointer's, in the middle of the control. Following the real pointer was planned and is not built.
- **Coordinates:** the process is per-monitor DPI aware; UI Automation rectangles are physical pixels and the cursor window is positioned in physical pixels. Mixed-DPI multi-monitor setups are part of the Milestone 1 tests.
- Turned off on its own in Settings; the step log still shows every action.

## 8. Tray

Show or hide Dodo, pause the agent, stop everything, open EsyPilot, quit. Quitting during a task asks first, because it stops the task.
