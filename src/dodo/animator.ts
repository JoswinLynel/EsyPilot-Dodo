import type { Mood } from "../shared/api";
import type { CharacterPack, Pose, Tone } from "./character";

type Key = "blink" | "lookX" | "lookY" | "lift" | "squash";
type Tween = { key: Key; from: number; to: number; start: number; dur: number };

const ease = (t: number) => (t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2);

/**
 * Turns the assistant's mood and idle timers into poses and asks the pack to draw them (decision D-021). It draws only
 * while something moves: at rest it waits for the next idle moment, so an idle Dodo costs next to nothing. With
 * "Animation effects" off in Windows it shows still poses only.
 */
export class Animator {
  private pose: Pose = { mood: "idle", t: 0, blink: 0, lookX: 0, lookY: 0, lift: 0, squash: 0 };
  private tweens: Tween[] = [];
  private raf = 0;
  private timer = 0;
  private readonly born = performance.now();
  private readonly still = matchMedia("(prefers-reduced-motion: reduce)");
  private readonly ctx: CanvasRenderingContext2D;

  constructor(private readonly canvas: HTMLCanvasElement, private readonly pack: CharacterPack, private tone: Tone, scale = 1) {
    const dpr = (devicePixelRatio || 1) * scale;
    canvas.width = Math.round(pack.width * dpr);
    canvas.height = Math.round(pack.height * dpr);
    canvas.style.width = `${pack.width * scale}px`;
    canvas.style.height = `${pack.height * scale}px`;
    this.ctx = canvas.getContext("2d")!;
    this.draw();
    this.scheduleIdle();
  }

  setMood(mood: Mood) {
    if (mood === this.pose.mood) return;
    this.pose.mood = mood;
    const now = performance.now();
    this.tweens = [];
    for (const key of ["lift", "lookX", "lookY", "blink"] as const) this.tweens.push({ key, from: this.pose[key], to: 0, start: now, dur: 200 });
    if (mood === "waiting" || mood === "done") this.hop(now + 200);
    if (mood === "stopped") this.tweens.push({ key: "squash", from: 0.08, to: 0, start: now, dur: 320 });
    this.kick();
  }

  setTone(tone: Tone) {
    if (tone === this.tone) return;
    this.tone = tone;
    this.draw();
  }

  destroy() {
    cancelAnimationFrame(this.raf);
    clearTimeout(this.timer);
  }

  private moving() {
    return !this.still.matches && (this.tweens.length > 0 || this.pose.mood === "listening" || this.pose.mood === "speaking");
  }

  private kick() {
    if (this.still.matches) {
      this.tweens = [];
      this.draw();
    } else if (!this.raf) {
      this.raf = requestAnimationFrame(this.frame);
    }
  }

  private frame = (now: number) => {
    this.raf = 0;
    this.pose.t = (now - this.born) / 1000;
    for (const tw of this.tweens) {
      if (now < tw.start) continue;
      this.pose[tw.key] = tw.from + (tw.to - tw.from) * ease(Math.min(1, (now - tw.start) / tw.dur));
    }
    this.tweens = this.tweens.filter((tw) => now < tw.start + tw.dur);
    if (this.pose.mood === "listening") {
      this.pose.lift = 3 + 2 * Math.sin(this.pose.t * Math.PI * 2.2); // a gentle bob while it listens
      this.pose.lookY = -0.3;
    }
    this.draw();
    if (this.moving()) this.raf = requestAnimationFrame(this.frame);
  };

  private draw() {
    const dpr = this.canvas.width / this.pack.width;
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.ctx.clearRect(0, 0, this.pack.width, this.pack.height);
    this.pack.draw(this.ctx, this.pose, this.tone);
  }

  /** Every few seconds at rest: a blink, a look around, or now and then a little hop. More often while it works. */
  private scheduleIdle() {
    this.timer = window.setTimeout(() => {
      if (!this.still.matches && !document.hidden) this.idleMoment(performance.now());
      this.scheduleIdle();
    }, this.pose.mood === "working" ? 1800 : 3000 + Math.random() * 5000);
  }

  private hop(start: number) {
    const add = (key: Key, from: number, to: number, after: number, dur: number) => this.tweens.push({ key, from, to, start: start + after, dur });
    add("squash", 0, 0.08, 0, 110);
    add("squash", 0.08, -0.05, 110, 170);
    add("lift", 0, 7, 110, 190);
    add("lift", 7, 0, 300, 230);
    add("squash", -0.05, 0.06, 300, 230);
    add("squash", 0.06, 0, 530, 160);
  }

  private idleMoment(now: number) {
    const mood = this.pose.mood;
    if (mood === "listening" || mood === "speaking" || mood === "stopped" || mood === "done") return;
    const roll = mood === "idle" ? Math.random() : mood === "working" ? 0.7 : 0; // at work it looks around, else it blinks
    const add = (key: Key, from: number, to: number, after: number, dur: number) => this.tweens.push({ key, from, to, start: now + after, dur });
    if (roll < 0.6) {
      add("blink", 0, 1, 0, 70);
      add("blink", 1, 0, 70, 110);
    } else if (roll < 0.9) {
      const x = (Math.random() * 2 - 1) * 0.85, y = (Math.random() * 2 - 1) * 0.4;
      add("lookX", this.pose.lookX, x, 0, 260);
      add("lookY", this.pose.lookY, y, 0, 260);
      add("lookX", x, 0, 1100, 320);
      add("lookY", y, 0, 1100, 320);
    } else {
      this.hop(now);
    }
    this.kick();
  }
}
