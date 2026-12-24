// Springs described by response (seconds) and damping. The curve is worked out ahead and played by
// the browser's compositor, so it stays smooth while the page itself is busy. Where it is and how
// fast is known at any time: a new target, or a finger, takes over from there without a jump.

export interface Feel {
  response: number;
  damping: number;
}
export const SHEET: Feel = { response: 0.42, damping: 0.88 };
export const ROW: Feel = { response: 0.36, damping: 0.8 };

type Draw = (x: number) => Keyframe;
type Target = readonly [Element | null, Draw];

export function motionReduced(): boolean {
  return typeof document !== "undefined" && document.documentElement.dataset.motion === "reduced";
}

export interface Curve {
  at: (seconds: number) => { x: number; v: number };
  /** Seconds until it stays within `rest` of the target. */
  length: number;
}

export function springCurve(from: number, speed: number, to: number, { response, damping }: Feel, rest: number): Curve {
  const w = (2 * Math.PI) / response;
  const z = Math.min(damping, 0.999);
  const wd = w * Math.sqrt(1 - z * z);
  const a = from - to;
  const b = (speed + z * w * a) / wd;
  const size = Math.hypot(a, b);
  return {
    length: size <= rest ? 0 : Math.log(size / rest) / (z * w),
    at: (t) => {
      const e = Math.exp(-z * w * t);
      const c = Math.cos(wd * t);
      const s = Math.sin(wd * t);
      return { x: to + e * (a * c + b * s), v: e * ((b * wd - z * w * a) * c - (a * wd + z * w * b) * s) };
    },
  };
}

const FRAMES_PER_SECOND = 90;

/** One number that moves, and what it looks like on one or more elements. */
export class Motion {
  private running: Animation[] = [];
  private curve: Curve | null = null;
  private to: number;

  constructor(
    private targets: () => Target[],
    start: number,
    private feel: Feel,
    /** Distance from the target that nobody sees. */
    private rest: number,
  ) {
    this.to = start;
  }

  get target() {
    return this.to;
  }

  now(): { x: number; v: number } {
    const time = this.running[0]?.currentTime;
    if (!this.curve || typeof time !== "number") return { x: this.to, v: 0 };
    return this.curve.at(time / 1000);
  }

  private stop() {
    for (const a of this.running) {
      a.onfinish = null;
      a.cancel();
    }
    this.running = [];
    this.curve = null;
  }

  private draw(x: number) {
    for (const [el, look] of this.targets()) if (el) Object.assign((el as HTMLElement).style, look(x));
  }

  /** Be there at once, for example under a finger. */
  set(x: number) {
    this.stop();
    this.to = x;
    this.draw(x);
  }

  /** Go there from wherever it is, at the speed it has or the one given. */
  go(to: number, done?: () => void, speed?: number) {
    const { x, v } = this.now();
    this.stop();
    this.to = to;
    this.draw(to);
    const curve = springCurve(x, speed ?? v, to, this.feel, this.rest);
    const els = this.targets().filter(([el]) => !!el) as [Element, Draw][];
    if (motionReduced() || curve.length === 0 || !els.length || typeof els[0][0].animate !== "function") {
      done?.();
      return;
    }
    const n = Math.max(2, Math.ceil(curve.length * FRAMES_PER_SECOND));
    const xs = Array.from({ length: n + 1 }, (_, i) => (i === n ? to : curve.at((curve.length * i) / n).x));
    this.curve = curve;
    this.running = els.map(([el, look]) => el.animate(xs.map(look), { duration: curve.length * 1000 }));
    this.running[0].onfinish = () => {
      this.stop();
      done?.();
    };
  }

  dispose() {
    this.stop();
  }
}
