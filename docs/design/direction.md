# Design direction

Status: approved by the owner on 20 December 2026 and built in Milestone 1 (decision D-026). It replaces the Milestone 0 proposal, which used the EsyAI house kit from EsyType; the owner found that it looked exactly like EsyType and asked for a full change.

Design canvas: the "EsyPilot redesign" artifact (Home, Settings, Dodo and the capsule, the panel, Dodo's colours). Order of authority: the owner's decisions, then Apple's guidelines (`apple-design` skill, Liquid Glass), then the unslop skill's audit.

## 1. Direction

- **Product.** EsyPilot does jobs in your Windows apps when you ask, shows each step and asks before anything that can't be undone.
- **Character.** Friendly, attentive, shows its working.
- **World.** A morning field: daylight, soft green hills, a small companion keeping a checklist.
- **Moment.** The field with Dodo on a hill: the one rich thing on a page (Home and Dodo pages). Everything around it is quiet.
- **Signature.** The step trail, one dot per checked step (arrives with tasks in a later milestone).

Not EsyType: white pages and moss green instead of black glass with blue and amber, Segoe UI Variable instead of Instrument Serif italic, no full stop in the wordmark, no voice bars.

## 2. Glass, the iOS way

Liquid Glass rules from Apple's guidelines: glass only on what floats above the content, never on the content itself.

| Glass | Not glass |
|---|---|
| Sidebar, the ask bar on the field, the capsule, the panel | Pages, cards, lists, settings rows: solid white |

- Glass is white at 62 % with a 28 px blur, 1.5 saturation, a white hairline and a bright top edge.
- The capsule is dark moss glass with white text, so it reads over any window.
- Only the main action is coloured (moss): the mic, Send, a switch that is on.
- **Reduce transparency** turns every glass surface solid (`#f3f5f0`); **more contrast** turns it white with a darker edge; **reduce motion** stops transitions and Dodo's idle moves.
- The capsule and the panel float over other apps, and CSS cannot blur another app's window. They are nearly solid in Milestone 1. Real blur there needs Windows 11 acrylic (DWM system backdrop) through the `windows` crate already in use; not tried yet with Dodo's transparent window.

## 3. Tokens (`src/styles/pilot.css`)

| Token | Value | Use |
|---|---|---|
| Page | `#ffffff`, faint green `#e3f2db` on the left behind the sidebar | Window |
| Text | `#1a1d19` / `#3f453d` / `#5c6259` | Primary, secondary, muted |
| Moss | `#2f6b45` (white on it 6.4:1), pressed `#234f33` | The main action, switches, selection |
| Careful | dot `#c2852b`, text `#8a510a` | "No AI provider yet", warnings, always beside words |
| Line | text colour at 8 % | Card edges and rows |
| Radius | 12 rows and nav, 22 cards, 24 to 28 floating glass, pills fully round | |
| Type | Segoe UI Variable Display for titles (32 / 26 px, 600), Text for the rest (14 px, 13 px for descriptions) | Built into Windows 11, nothing to download |

## 4. Dodo

Soft, rounded and blob-like after the owner's three references: a mound with dark glossy eyes, rosy cheeks and a highlight. Four colours, chosen in Settings: mint (default), sky, peach and stone. The capsule and panel show Dodo's face in a circle. The placeholder is drawn in code (`src/dodo/packs/placeholder.ts`); the finished art replaces that one file.

## 5. The agent cursor

The owner's traced arrow, and only that (D-020). Unchanged by the redesign.
