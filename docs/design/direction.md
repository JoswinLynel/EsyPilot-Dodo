# Design direction

Status: proposed in Milestone 0, waiting for the owner. No screens exist yet, so this is a direction, not a review of built UI.

Order of authority: the owner's decisions, then the EsyAI house design (`esyai-design` skill, taken from EsyType), then Apple's guidelines (`apple-design` skill). The unslop skill was used to audit the references and shape the direction; it changes nothing the owner has decided.

## 1. Audit of the references (unslop)

| Reference | What works | Signs to avoid |
|---|---|---|
| EsyPilot app icon (green cloud-flower with dark arrow) | The arrow is specific and ownable: a heading, pointing right | Soft green glow and blurred inner gradient around the flower; at tray and taskbar sizes (16 to 24 px) the glow turns to a blur and only the arrow survives |
| Mascot references (green blob with glasses, duck, character in an egg suit) | Soft matte clay material, simple faces, readable silhouettes, emotion carried by eyes and posture | The rounded clay blob is itself a current trend; a Dodo that is just another blob will look like a template |
| Cloud icons with googly eyes (Day 19, design30club) | Playful, consistent set | Third-party work; googly eyes are a trend sign. Quality reference only |
| Owl sticker sheet | Range of emotions in readable poses | A trademarked character. Reference for emotional range only: Dodo must not share its shape, saturated green or eye style. A green cartoon bird invites the comparison, see section 4 |
| Freefall cards and states | Well made and specific: step list with timings, a clear state set, Esc twice, Cancel and Now, made-up sample data | Blue-to-peach washes at the card bottoms; the orange accent and the drop are Freefall's own. Take the patterns, not the look |
| EsyType screens (house) | Already unslopped (9 December 2026) | None |

Verdict: light slop in the references, none in the house design. Proposal: keep the house chrome as it is and put all of EsyPilot's character into two moments, Dodo and the arrow.

## 2. Direction

- **Product.** A Windows assistant that carries out desktop tasks people ask for by voice and shows each step as it goes.
- **Character.** Patient, exact, a little playful. Dodo carries the play; the chrome stays exact.
- **World.** A navigator's chart table on a sunny desk: sage chart paper, pencilled routes, brass instruments. This is where the owner's sage green and restrained amber come from, and the compass hint the brief asks for.
- **Moments.** (1) Dodo on the desktop, the one rendered object. (2) In the app, the stage shows the last task as bars, one per step, with the arrow at the current step.
- **Signature.** The heading arrow: the owner's right-pointing arrow as the agent's cursor, the current-step marker and the status capsule. Nowhere else.

Template check: swap the name for another assistant and the arrow-as-cursor, the step bars and a dodo on the desk would not fit it. The direction is specific to this product.

## 3. The main application (house kit)

Built from the EsyAI kit unchanged: black and white chrome, clear glass cards with the faint blue and amber glow, Instrument Serif italic titles, system type for everything else, blue `#27669a` and amber `#dfa164` only on what is on, chosen or counted, the wordmark "EsyPilot." with its full stop.

- **Pages, in order of use:** Home, Tasks, Insights, Dodo, Settings, Help. The setup wizard runs first and can be reopened from Settings.
- **Stage sentence** (owner to choose): "Ask once. See every step." (recommended: it says what makes EsyPilot different) or "Say it. Watch it happen."
- **The product's bars:** the steps of the last task. One bar per step, height from the step's duration, blue for done, amber for waiting on you, white for the step in progress. The house skill suggests exactly this ("the steps of a job"). The EsyType voice wave is not used.
- **Status capsule** at the bottom of the sidebar: provider and model, such as "Cloud · Haiku 5.5".

## 4. Colour: where sage green lives

The brief asks for sage green and restrained amber-green; the house reserves blue and amber for state in every product. Proposal (owner decision D-015):

- Chrome and state colours follow the house, so EsyPilot sits beside EsyType as one family.
- **Sage green belongs to EsyPilot's identity only:** the arrow, Dodo, and the app icon. It is never used for buttons, backgrounds or text.
- Starting values, to be checked for contrast in Milestone 1: deep heading green `#1F3B2D` (the arrow's fill, from the icon), sage `#8FA88A`, brass `#C9A05A`. The cursor gets a 1.5 px white outline and a small neutral shadow so it reads on any wallpaper, light or dark.

**Dodo's body colour.** A green bird mascot will be compared with the well-known green owl. Two options:

- **A. Sage body, brass beak.** Closest to the brief's palette; muted enough to differ from a saturated green, but the comparison remains possible.
- **B. Warm stone body, brass beak, a sage scarf.** Recommended as the default: clearly its own, and sage still carries the identity. A becomes one of the colourways.

## 5. Dodo, the character

An original dodo, not a blob:

- Stout pear-shaped body, a large hooked beak in brass, tiny wings, a three-feather tail tuft. The beak and tuft make the silhouette recognisable at 48 px.
- Small dark oval eyes with one highlight; expression from eyelids and posture, not googly eyes or accessories.
- Soft matte clay with a gentle top light and a neutral contact shadow, as in the owner's references; no glow, no gloss.
- Its cat: smaller, simpler, a separate layer so it can be left out.
- Idle activities from the brief; agent states each have a pose that reads without colour (for colour-blind people and high contrast).

Production is the largest non-engineering risk. Rendered frame animation needs an artist (illustrator or 3D), or a Blender rig. Image generators can help with concept stills, but they do not keep a character consistent from frame to frame, so they are not a route to final animation. Milestone 1 uses a flat placeholder drawn in code and labelled as one. No image generation, paid or free, starts without the owner's yes. Owner decision D-011.

A note on the name, offered once: "dodo" also means a foolish person, and "dead as a dodo" is a common phrase. Charming for a companion; worth a moment's thought for an agent people must trust with their email.

## 6. The cursor's states

The owner's arrow, pointing right, hot spot at the tip. Each state reads by shape and motion as well as colour:

| State | Look |
|---|---|
| Moving to a target | Glides 180 to 400 ms with a short fading trail |
| Acting | One pulse ring at the tip, after the action returned success |
| Waiting for approval | Still, amber ring, pause bars |
| Error | Shakes once, red ring, with a message in the panel |
| Done | A small check, then fades out |

In Windows high-contrast mode the arrow is drawn in the system highlight colour.

## 7. Apple guidelines that shape this (apple-design)

- `generative-ai.md › Inputs`: "Consider consequences and get permission before performing irreversible or potentially problematic tasks." The approval card and risk classes.
- `generative-ai.md › Outputs`: give specific feedback during generation rather than "Processing…". Steps say "Looking for Cecilia in your contacts", not "Working".
- `generative-ai.md › Privacy`: make sure people know their information may be sent to a server and what is shared. The setup and panel notices.
- `motion.md › Best practices`: "Make motion optional." Reduced motion gives still poses; state is always in text too.
- `motion.md › Best practices`: avoid motion on frequent interactions. Dodo plays only when idle, in short bursts.
- `panels.md › HUD-style panels`: "Keep HUDs small." The conversation panel stays compact and never covers the target app.
- `branding.md › Best practices`: "Ensure branding always defers to content." Dodo steps aside when the agent acts beneath it and hides in full-screen apps.

## 8. Checks for every screen

Every UI milestone ends with: the house checklist (both themes, keyboard only, empty, loading and error states), an `apple-design` review, and an unslop pass that leaves the owner's decisions alone. Screens are shown to the owner as screenshots before they are called done.
