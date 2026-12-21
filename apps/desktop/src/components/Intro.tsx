import { useEffect, useRef, useState } from "react";
import logo from "../../../../assets/logo.txt?raw";
import { reducedMotion } from "../motion";

/** One character per pixel, as in the icons. The tile is lifted a shade so it shows on the background. */
const COLOURS: Record<string, string> = { k: "#1c1c1f", w: "#f2f2f2", o: "#ff4d00", p: "#ff2e88", c: "#19d3da", y: "#ffd400" };
const ROWS = logo.trim().split("\n");
/** Screen pixels per logo pixel, and per wall block and its texture squares. */
const CELL = 6;
const BLOCK = 48;
const GRAIN = BLOCK / 8;
/** How far from the centre the wall gives way, in blocks. */
const HOLE = 3.6;

/** Milliseconds: the first block breaks, the logo starts forward and arrives, and the intro ends. */
const BREAK = 420;
const RISE = 850;
const ARRIVE = 1450;
const END = 1850;

const easeOut = (t: number) => 1 - (1 - t) ** 3;
const clamp = (t: number) => Math.min(1, Math.max(0, t));
/** Repeatable noise: the wall always breaks the same way. */
const noise = (n: number) => Math.abs(Math.sin(n * 12.9898) * 43758.5453) % 1;

/** The blocks around the centre of the window. `breaks` is when each one gives way, if it does. */
function wall(width: number, height: number) {
  const columns = Math.ceil(width / 2 / BLOCK) + 1;
  const rows = Math.ceil(height / 2 / BLOCK) + 1;
  const blocks = [];
  for (let row = -rows; row < rows; row++) {
    for (let column = -columns; column < columns; column++) {
      const seed = (row + 50) * 101 + column + 50;
      // Ragged, so the hole is not a circle.
      const distance = Math.hypot(column + 0.5, row + 0.5) + (noise(seed) - 0.5) * 1.4;
      const breaks = distance < HOLE ? BREAK + (distance / HOLE) * 620 : null;
      blocks.push({ x: column * BLOCK, y: row * BLOCK, seed, distance, breaks });
    }
  }
  return blocks;
}

/** The logo at one screen pixel per logo pixel, to be enlarged without smoothing. */
function logoSprite() {
  const sprite = document.createElement("canvas");
  sprite.width = ROWS[0].length;
  sprite.height = ROWS.length;
  const context = sprite.getContext("2d");
  ROWS.forEach((row, y) =>
    [...row].forEach((key, x) => {
      if (context && key in COLOURS) {
        context.fillStyle = COLOURS[key];
        context.fillRect(x, y, 1, 1);
      }
    }),
  );
  return sprite;
}

function draw(context: CanvasRenderingContext2D, blocks: ReturnType<typeof wall>, sprite: HTMLCanvasElement, time: number) {
  const { width, height } = context.canvas;
  const [cx, cy] = [Math.floor(width / 2), Math.floor(height / 2)];
  const square = (x: number, y: number, size: number, colour: string) => {
    context.fillStyle = colour;
    context.fillRect(cx + Math.round(x), cy + Math.round(y), size, size);
  };

  // Behind the wall: the app's background, warmed by a light that grows as it opens.
  context.fillStyle = "#0d0d0e";
  context.fillRect(0, 0, width, height);
  const glow = context.createRadialGradient(cx, cy, 0, cx, cy, HOLE * BLOCK);
  glow.addColorStop(0, `rgb(255 77 0 / ${0.35 * clamp((time - BREAK) / 700)})`);
  glow.addColorStop(1, "rgb(255 77 0 / 0)");
  context.fillStyle = glow;
  context.fillRect(0, 0, width, height);

  for (const block of blocks) {
    if (block.breaks !== null && time >= block.breaks) continue;
    square(block.x, block.y, BLOCK, "#000");
    for (let i = 0; i < 9; i++) {
      const at = Math.floor(noise(block.seed + i) * 64);
      square(block.x + (at % 8) * GRAIN, block.y + Math.floor(at / 8) * GRAIN, GRAIN, i < 6 ? "#0b0b0d" : "#141417");
    }
    // Cracks wander out from the middle of the blocks near the centre until they give way.
    if (block.distance < HOLE + 1) {
      const due = block.breaks ?? BREAK + 900;
      const steps = Math.floor(clamp((time - due + 420) / 420) * (block.breaks === null ? 4 : 9));
      for (let arm = 0; arm < 3; arm++) {
        let [x, y] = [3, 4];
        for (let step = 0; step < steps; step++) {
          square(block.x + x * GRAIN, block.y + y * GRAIN, GRAIN, "#35353c");
          const turn = noise(block.seed + arm * 31 + step);
          if (turn < 0.5) x += arm === 0 ? -1 : 1;
          if (turn > 0.3) y += arm === 2 ? -1 : 1;
          if (x < 0 || x > 7 || y < 0 || y > 7) break;
        }
      }
    }
  }

  // The logo comes forward out of the gap.
  if (time > RISE) {
    const t = clamp((time - RISE) / (ARRIVE - RISE));
    // Overshoots a little, then settles.
    const scale = 0.2 + 0.8 * (1 + 2.7 * (t - 1) ** 3 + 1.7 * (t - 1) ** 2);
    const size = Math.round((ROWS.length * CELL * scale) / 2) * 2;
    context.imageSmoothingEnabled = false;
    context.globalAlpha = clamp(t * 4);
    context.drawImage(sprite, cx - size / 2, cy - size / 2, size, size);
    context.globalAlpha = 1;
  }

  // Chips from broken blocks fly out and fall, in front of everything.
  for (const block of blocks) {
    if (block.breaks === null) continue;
    const age = (time - block.breaks) / 1000;
    if (age < 0 || age > 0.6) continue;
    context.globalAlpha = 1 - easeOut(age / 0.6) ** 4;
    for (let i = 0; i < 7; i++) {
      const [a, b] = [noise(block.seed + i * 7), noise(block.seed + i * 13)];
      const x = block.x + a * BLOCK + (block.x + BLOCK / 2) * a * age * 2;
      const y = block.y + b * BLOCK + (b * 260 - 220) * age + 900 * age * age;
      square(x, y, i < 3 ? GRAIN * 2 : GRAIN, ["#000", "#1b1b1f", "#2c2c32"][i % 3]);
    }
    context.globalAlpha = 1;
  }
}

/** A black wall of blocks breaks open and the logo comes out. Any click or key skips it. */
export function Intro() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [stage, setStage] = useState<"playing" | "leaving" | "gone">(reducedMotion() ? "gone" : "playing");

  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (stage !== "playing" || !element || !context) return;
    let start: number | undefined;
    let blocks: ReturnType<typeof wall> = [];
    const sprite = logoSprite();
    let frame = requestAnimationFrame(function tick(now) {
      start ??= now;
      // The window may still be settling (tiling); a stale size would stretch the squares.
      if (!blocks.length || element.width !== element.clientWidth || element.height !== element.clientHeight) {
        element.width = element.clientWidth;
        element.height = element.clientHeight;
        blocks = wall(element.width, element.height);
      }
      draw(context, blocks, sprite, now - start);
      if (now - start < END) frame = requestAnimationFrame(tick);
      else setStage("leaving");
    });
    return () => cancelAnimationFrame(frame);
  }, [stage]);

  useEffect(() => {
    if (stage !== "playing") return;
    const skip = (e: Event) => {
      // The key that skips must not also pause the music.
      e.preventDefault();
      e.stopPropagation();
      setStage("leaving");
    };
    addEventListener("keydown", skip, true);
    addEventListener("pointerdown", skip, true);
    return () => {
      removeEventListener("keydown", skip, true);
      removeEventListener("pointerdown", skip, true);
    };
  }, [stage]);

  if (stage === "gone") return null;
  return (
    <canvas
      ref={canvas}
      className={`intro ${stage}`}
      aria-hidden="true"
      onAnimationEnd={() => stage === "leaving" && setStage("gone")}
    />
  );
}
