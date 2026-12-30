import type { CharacterPack, Pose, Tone } from "../character";

/**
 * Milestone 1's stand-in Dodo, drawn in code after the approved redesign (docs/design/direction.md): a soft rounded
 * mound with dark glossy eyes, rosy cheeks and a highlight, in four colours. The finished art replaces this file
 * (decisions D-011, D-021). Drawn in a 120 by 120 box.
 */
const palette: Record<Tone, { top: string; bottom: string; edge: string }> = {
  mint: { top: "#d3f0c2", bottom: "#8fcd84", edge: "#78b46f" },
  sky: { top: "#d6ecfb", bottom: "#8fc3ea", edge: "#74a9d2" },
  peach: { top: "#fde3cf", bottom: "#f2ae84", edge: "#d9946b" },
  stone: { top: "#ecebe6", bottom: "#bdbab0", edge: "#a29f95" },
};
const ink = "#1c2a1d";

/** Cheeks, eyes and mouth, in the 120 box, for both the whole Dodo and the face. */
function features(ctx: CanvasRenderingContext2D, pose: Pose) {
  ctx.fillStyle = "rgba(239, 159, 151, 0.55)";
  for (const x of [37, 83]) {
    ctx.beginPath();
    ctx.ellipse(x, 73, 6.5, 3.6, 0, 0, Math.PI * 2);
    ctx.fill();
  }
  const { mood } = pose;
  const listening = mood === "listening", wide = listening || mood === "waiting";
  const r = wide ? 6 : 5.2, ey = wide ? 60 : 62;
  const lid = Math.max(pose.blink, mood === "stopped" ? 0.45 : mood === "working" ? 0.2 : 0);
  // Thinking looks up, working looks at the screen beside it.
  const [gx, gy] = mood === "thinking" || mood === "hearing" ? [-0.5, -1.2] : mood === "working" ? [-1, 0] : [0, 0];
  const dx = (pose.lookX * (mood === "working" ? 0.7 : 1) + gx) * 3, dy = (pose.lookY + gy) * 2.5;
  ctx.strokeStyle = ink;
  ctx.fillStyle = ink;
  ctx.lineCap = "round";
  // Brows: raised when it waits for the person, sloping when something is not finished.
  if (mood === "waiting" || mood === "problem") {
    ctx.lineWidth = 2.4;
    for (const [x, out] of [[46, -1], [74, 1]]) {
      ctx.beginPath();
      ctx.moveTo(x + out * 5.5, mood === "waiting" ? 48.5 : 53);
      if (mood === "waiting") ctx.quadraticCurveTo(x, 45, x - out * 5.5, 48.5);
      else ctx.lineTo(x - out * 4.5, 49.5);
      ctx.stroke();
    }
  }
  for (const x of [46, 74]) {
    const ry = r * (1 - lid);
    if (mood === "done") {
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.moveTo(x - 5.5, 64);
      ctx.quadraticCurveTo(x, 56, x + 5.5, 64);
      ctx.stroke();
      continue;
    }
    if (ry < 1.2) {
      ctx.lineWidth = 2.6;
      ctx.beginPath();
      ctx.moveTo(x - r + dx, ey + dy);
      ctx.quadraticCurveTo(x + dx, ey + 3 + dy, x + r + dx, ey + dy);
      ctx.stroke();
      continue;
    }
    ctx.fillStyle = ink;
    ctx.beginPath();
    ctx.ellipse(x + dx, ey + dy, r, ry, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = "#ffffff";
    ctx.beginPath();
    ctx.arc(x + dx + r * 0.35, ey + dy - ry * 0.4, r * 0.33, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.fillStyle = ink;
  ctx.lineWidth = 2.6;
  ctx.beginPath();
  if (listening) {
    ctx.ellipse(60, 77, 4.2, 4.8, 0, 0, Math.PI * 2);
    ctx.fill();
  } else if (mood === "speaking") {
    ctx.ellipse(60, 76.5, 5.4, 1.6 + 2.8 * Math.abs(Math.cos(pose.t * 9)), 0, 0, Math.PI * 2);
    ctx.fill();
  } else if (mood === "problem") {
    ctx.moveTo(54, 78);
    ctx.quadraticCurveTo(60, 73.5, 66, 78);
    ctx.stroke();
  } else if (mood === "done") {
    ctx.moveTo(51, 73);
    ctx.quadraticCurveTo(60, 83, 69, 73);
    ctx.stroke();
  } else if (mood === "thinking" || mood === "hearing" || mood === "working") {
    ctx.moveTo(56, 76.5);
    ctx.quadraticCurveTo(60, 78.5, 64, 76.5);
    ctx.stroke();
  } else if (mood === "stopped") {
    ctx.moveTo(55, 76);
    ctx.lineTo(65, 76);
    ctx.stroke();
  } else {
    ctx.moveTo(53, 74);
    ctx.quadraticCurveTo(60, 79.5, 67, 74);
    ctx.stroke();
  }
}

function highlight(ctx: CanvasRenderingContext2D, x: number, y: number, rx: number, ry: number, angle: number) {
  ctx.fillStyle = "rgba(255, 255, 255, 0.5)";
  ctx.beginPath();
  ctx.ellipse(x, y, rx, ry, angle, 0, Math.PI * 2);
  ctx.fill();
}

export const placeholder: CharacterPack = {
  id: "placeholder",
  name: "Dodo (placeholder)",
  width: 120,
  height: 120,
  draw(ctx, pose, tone) {
    const c = palette[tone] ?? palette.mint;
    // Contact shadow: smaller when lifted.
    const shrink = Math.max(0.55, 1 - pose.lift / 30);
    ctx.fillStyle = "rgba(30, 55, 30, 0.14)";
    ctx.beginPath();
    ctx.ellipse(60, 108, 40 * shrink, 5 * shrink, 0, 0, Math.PI * 2);
    ctx.fill();

    // Squash and lift about the middle of the base, then draw in the 120 box.
    ctx.save();
    ctx.translate(60, 104 - pose.lift);
    ctx.scale(1 + pose.squash, 1 - pose.squash);
    ctx.translate(-60, -104);
    const body = new Path2D("M18 104 Q13 104 13 97 C13 58 31 19 60 19 C89 19 107 58 107 97 Q107 104 102 104 Z");
    const fill = ctx.createLinearGradient(0, 19, 0, 104);
    fill.addColorStop(0, c.top);
    fill.addColorStop(1, c.bottom);
    ctx.fillStyle = fill;
    ctx.fill(body);
    ctx.strokeStyle = c.edge;
    ctx.lineWidth = 1.2;
    ctx.stroke(body);
    highlight(ctx, 43, 39, 12, 6.5, (-24 * Math.PI) / 180);
    features(ctx, pose);
    ctx.restore();
  },
  drawFace(ctx, size, pose, tone) {
    const c = palette[tone] ?? palette.mint;
    ctx.save();
    ctx.translate(size / 2, size / 2);
    ctx.scale(size / 110, size / 110);
    ctx.translate(-60, -62);
    const fill = ctx.createLinearGradient(0, 8, 0, 116);
    fill.addColorStop(0, c.top);
    fill.addColorStop(1, c.bottom);
    ctx.fillStyle = fill;
    ctx.beginPath();
    ctx.arc(60, 62, 54, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = c.edge;
    ctx.lineWidth = 1.2;
    ctx.stroke();
    highlight(ctx, 40, 32, 14, 7.5, (-28 * Math.PI) / 180);
    features(ctx, pose);
    ctx.restore();
  },
  swatch(tone) {
    const c = palette[tone] ?? palette.mint;
    return [c.top, c.bottom];
  },
};

export type { Pose };
