import { useEffect, useLayoutEffect, useRef } from "react";
import type { Mood, Tone } from "../shared/api";
import { Animator } from "./animator";
import { placeholder } from "./packs/placeholder";

/** The character pack in use. Replacing Dodo's art means changing this one line (decision D-021). */
export const pack = placeholder;

/** The whole Dodo, animated. `scale` 1 is the pack's own size. */
export function Character({ mood, tone, scale = 1 }: { mood: Mood; tone: Tone; scale?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const animator = useRef<Animator | null>(null);
  useEffect(() => {
    animator.current = new Animator(canvas.current!, pack, tone, scale);
    return () => animator.current?.destroy();
  }, [scale]);
  useEffect(() => animator.current?.setMood(mood), [mood]);
  useEffect(() => animator.current?.setTone(tone), [tone]);
  return <canvas ref={canvas} aria-hidden="true" style={{ display: "block" }} />;
}

/** Dodo's face in a circle, still, for the capsule and the panel. */
export function Face({ mood, tone, size }: { mood: Mood; tone: Tone; size: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const c = canvas.current!, dpr = devicePixelRatio || 1;
    c.width = Math.round(size * dpr);
    c.height = Math.round(size * dpr);
    const ctx = c.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size, size);
    pack.drawFace(ctx, size, { mood, t: 0, blink: 0, lookX: 0, lookY: 0, lift: 0, squash: 0 }, tone);
  }, [mood, tone, size]);
  return <canvas ref={canvas} aria-hidden="true" style={{ width: size, height: size, display: "block", flex: "none" }} />;
}
