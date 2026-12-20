import type { Mood, Tone } from "../shared/api";

/**
 * What a Dodo character pack draws (decision D-021). The animator decides the pose; the pack only draws it, so the
 * placeholder in packs/placeholder.ts and the finished art (a sprite pack) are interchangeable. Nothing here knows
 * about tasks, tools or the agent; Dodo hears only the assistant's mood.
 */
export type Pose = {
  mood: Mood;
  /** Seconds since the animator started, for small continuous motion such as listening. */
  t: number;
  /** 0 open, 1 closed. */
  blink: number;
  /** Where the eyes look, -1..1 on each axis. */
  lookX: number;
  lookY: number;
  /** Pixels the body is lifted (a hop or a bob). */
  lift: number;
  /** 0 none; positive squashes wider and lower, negative stretches taller. */
  squash: number;
};

/** Dodo's colours, chosen in Settings. Every pack draws all four (decision D-026). */
export type { Tone };
export const tones: { id: Tone; name: string }[] = [
  { id: "mint", name: "Mint" },
  { id: "sky", name: "Sky" },
  { id: "peach", name: "Peach" },
  { id: "stone", name: "Stone" },
];

export interface CharacterPack {
  id: string;
  name: string;
  /** CSS pixels the character needs at scale 1; the Dodo window is sized to this (the Rust core does not know it). */
  width: number;
  height: number;
  /** The whole character, for the desktop and the home page. */
  draw(ctx: CanvasRenderingContext2D, pose: Pose, tone: Tone): void;
  /** Just the face in a circle, `size` pixels across, for the capsule and the panel. */
  drawFace(ctx: CanvasRenderingContext2D, size: number, pose: Pose, tone: Tone): void;
  /** The tone's two body colours, for swatches. */
  swatch(tone: Tone): [string, string];
}
