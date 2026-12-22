// Path builders for the copper-plate line-art. Pure and deterministic: every
// call returns SVG path data, so the same drawing is produced on each render.

export type Pt = readonly [number, number];

const n2 = (v: number) => String(Math.round(v * 100) / 100);
const at = (p: Pt) => `${n2(p[0])} ${n2(p[1])}`;
const mix = (a: Pt, b: Pt, t: number): Pt => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];

/** Degrees clockwise from north. */
export function polar(cx: number, cy: number, r: number, deg: number): Pt {
  const a = ((deg - 90) * Math.PI) / 180;
  return [cx + r * Math.cos(a), cy + r * Math.sin(a)];
}

export function circle(cx: number, cy: number, r: number): string {
  return `M${n2(cx - r)} ${n2(cy)}a${n2(r)} ${n2(r)} 0 1 0 ${n2(2 * r)} 0a${n2(r)} ${n2(r)} 0 1 0 ${n2(-2 * r)} 0Z`;
}

/** Radial strokes around a centre, with slightly uneven lengths like a hand-cut plate. */
export function rays(cx: number, cy: number, r0: number, r1: number, count: number, uneven = 0.18): string {
  let d = "";
  for (let i = 0; i < count; i++) {
    const wobble = 1 - uneven * (((i * 7) % 5) / 4);
    const deg = (360 * i) / count;
    const start = r0 + (r1 - r0) * uneven * (((i * 5) % 7) / 6) * 0.8;
    d += `M${at(polar(cx, cy, start, deg))}L${at(polar(cx, cy, Math.max(start, r0 + (r1 - r0) * wobble), deg))}`;
  }
  return d;
}

/** Bowed parallel strokes across a box; clip them to a shape for hatching. */
export function hatch(x: number, y: number, w: number, h: number, step: number, deg: number, bow = 0): string {
  const a = (deg * Math.PI) / 180;
  const u: Pt = [Math.cos(a), Math.sin(a)];
  const v: Pt = [-u[1], u[0]];
  const c: Pt = [x + w / 2, y + h / 2];
  const half = Math.hypot(w, h) / 2;
  let d = "";
  for (let o = -half; o <= half; o += step) {
    const p = (along: number, off: number): Pt => [c[0] + u[0] * along + v[0] * off, c[1] + u[1] * along + v[1] * off];
    d += `M${at(p(-half, o))}Q${at(p(0, o + bow))} ${at(p(half, o))}`;
  }
  return d;
}

/** Four-point star with concave sides. */
export function star4(cx: number, cy: number, r: number, ry = r * 1.15): string {
  const c = 0.12;
  return (
    `M${at([cx, cy - ry])}Q${at([cx + r * c, cy - ry * c])} ${at([cx + r, cy])}` +
    `Q${at([cx + r * c, cy + ry * c])} ${at([cx, cy + ry])}` +
    `Q${at([cx - r * c, cy + ry * c])} ${at([cx - r, cy])}` +
    `Q${at([cx - r * c, cy - ry * c])} ${at([cx, cy - ry])}Z`
  );
}

/** Slim curved blade (flight feather, leaf, petal) from root to tip. */
export function blade(root: Pt, tip: Pt, width: number, bend = 0): string {
  const dx = tip[0] - root[0];
  const dy = tip[1] - root[1];
  const len = Math.hypot(dx, dy) || 1;
  const nx = -dy / len;
  const ny = dx / len;
  const p = (t: number, off: number): Pt => [root[0] + dx * t + nx * off, root[1] + dy * t + ny * off];
  return (
    `M${at(root)}C${at(p(0.3, bend + width))} ${at(p(0.8, bend * 0.8 + width))} ${at(tip)}` +
    `C${at(p(0.75, bend * 0.8 - width * 0.7))} ${at(p(0.3, bend - width))} ${at(root)}Z`
  );
}

/** Irregular, softly lobed outline of a pressed wax seal. */
export function waxOutline(cx: number, cy: number, r: number, wobble = 0.06): string {
  const pts: Pt[] = [];
  const count = 20;
  for (let i = 0; i < count; i++) {
    const a = (i / count) * Math.PI * 2;
    const k = 1 + wobble * (Math.sin(a * 3 + 0.6) * 0.6 + Math.sin(a * 5 + 2) * 0.5);
    pts.push([cx + r * k * Math.cos(a), cy + r * k * Math.sin(a)]);
  }
  const mid = (i: number) => mix(pts[i % count], pts[(i + 1) % count], 0.5);
  let d = `M${at(mid(0))}`;
  for (let i = 1; i <= count; i++) d += `Q${at(pts[i % count])} ${at(mid(i))}`;
  return `${d}Z`;
}

export interface PlumeSpec {
  /** Bottom of the bare quill, bend of the shaft, tip. */
  foot: Pt;
  bend: Pt;
  tip: Pt;
  /** Half-widths of the two vanes, left of travel first. */
  width: readonly [number, number];
  /** Where the vane starts along the shaft (0–1). */
  from?: number;
  /** Positions of the splits in each vane (0–1 along the vane). */
  splits: readonly [readonly number[], readonly number[]];
  barbs?: number;
}

export interface Plume {
  vanes: [string, string];
  barbs: [string, string];
  /** Tapering outline of the shaft for a given width at the foot. */
  shaft: (width: number) => string;
}

/** A feather: two vanes with real splits along the barb direction, plus barb strokes and shaft. */
export function plume({ foot, bend, tip, width, from = 0.24, splits, barbs = 26 }: PlumeSpec): Plume {
  const shaftAt = (t: number): Pt => mix(mix(foot, bend, t), mix(bend, tip, t), t);
  const normal = (t: number): Pt => {
    const a = mix(foot, bend, t);
    const b = mix(bend, tip, t);
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    return [(b[1] - a[1]) / l, -(b[0] - a[0]) / l];
  };
  const span = 1 - from;
  const base = (s: number) => shaftAt(from + span * s * 0.95);
  const edge = (s: number, side: number, k = 1): Pt => {
    const t = from + span * (s + 0.24 * (1 - s));
    const swell = (0.42 + 0.58 * Math.sin(Math.min(1, s / 0.6) * (Math.PI / 2))) * Math.pow(1 - s, 0.95) * 1.62;
    const w = (side > 0 ? width[0] : width[1]) * swell * k;
    const c = shaftAt(Math.min(1, t));
    const nrm = normal(Math.min(1, t));
    return [c[0] + nrm[0] * w * side, c[1] + nrm[1] * w * side];
  };
  const vane = (side: number, cuts: readonly number[]) => {
    const stops = [0, ...cuts, 1];
    let d = `M${at(base(0))}`;
    for (let i = 0; i < stops.length - 1; i++) {
      const a = stops[i];
      const b = stops[i + 1];
      const last = i === stops.length - 2;
      const steps = 7;
      for (let j = 0; j <= steps; j++) {
        const f = j / steps;
        const s = a + (b - a) * f;
        // each tuft flares slightly towards its tip, so splits read as overlapping barbs
        d += `L${at(edge(s, side, last ? 0.93 + 0.07 * f : 0.9 + 0.15 * f * f))}`;
      }
      if (!last) d += `Q${at(mix(base(b), edge(b, side), 0.62))} ${at(mix(base(b), edge(b, side), 0.3))}Q${at(mix(base(b + 0.02), edge(b + 0.02, side), 0.6))} ${at(edge(b + 0.035, side, 0.88))}`;
    }
    return `${d}L${at(tip)}L${at(base(1))}Z`;
  };
  const strokes = (side: number) => {
    let d = "";
    for (let i = 1; i < barbs; i++) {
      const s = i / barbs;
      const b = base(s);
      const e = edge(s, side, 0.9);
      const m = mix(b, e, 0.5);
      const lift = mix(m, shaftAt(Math.min(1, from + span * (s + 0.2 * (1 - s)))), 0.3);
      d += `M${at(mix(b, e, 0.08))}Q${at(lift)} ${at(e)}`;
    }
    return d;
  };
  return {
    vanes: [vane(1, splits[0]), vane(-1, splits[1])],
    barbs: [strokes(1), strokes(-1)],
    shaft: (w) => {
      const side = (k: number) =>
        Array.from({ length: 13 }, (_, i) => {
          const t = (i / 12) * 0.95;
          const c = shaftAt(t);
          const nrm = normal(t);
          const h = (w / 2) * Math.pow(1 - t / 0.96, 0.7) * (t < 0.04 ? 0.6 : 1) * k;
          return `${at([c[0] + nrm[0] * h, c[1] + nrm[1] * h])}`;
        });
      return `M${side(1).join("L")}L${side(-1).reverse().join("L")}Z`;
    },
  };
}

/** Points of a compass rose, split into lit and shaded facets. */
export function roseFacets(cx: number, cy: number, long: number, waist: number, offset = 0): { lit: string; shade: string } {
  let lit = "";
  let shade = "";
  for (const d of [0, 90, 180, 270]) {
    const tip = at(polar(cx, cy, long, d + offset));
    lit += `M${tip}L${at(polar(cx, cy, waist, d + offset - 45))}L${n2(cx)} ${n2(cy)}Z`;
    shade += `M${tip}L${at(polar(cx, cy, waist, d + offset + 45))}L${n2(cx)} ${n2(cy)}Z`;
  }
  return { lit, shade };
}

/** One rose petal around a centre: a rounded fan with a faint point at the lip. */
export function petal(cx: number, cy: number, r: number, deg: number, spread: number): { shape: string; lip: string } {
  const q = (k: number, a: number): Pt => {
    const p = polar(cx, cy, r * k, deg + spread * a);
    return [p[0], cy + (p[1] - cy) * 0.93];
  };
  const lip = `${at(q(0.62, -1))}C${at(q(0.92, -1.1))} ${at(q(1, -0.55))} ${at(q(1.03, 0.05))}C${at(q(1.06, 0.4))} ${at(q(1, 1.05))} ${at(q(0.62, 1))}`;
  return { shape: `M${n2(cx)} ${n2(cy)}L${lip}Z`, lip: `M${lip}` };
}

/** Radial strokes confined to a sector, for shading a petal from its base outwards. */
export function sector(cx: number, cy: number, r0: number, r1: number, deg: number, spread: number, count: number): string {
  let d = "";
  for (let i = 0; i <= count; i++) {
    const a = deg - spread + (2 * spread * i) / count;
    const long = 1 - 0.35 * (((i * 3) % 5) / 4);
    const p = polar(cx, cy, r0, a);
    const e = polar(cx, cy, r0 + (r1 - r0) * long, a);
    d += `M${at([p[0], cy + (p[1] - cy) * 0.93])}L${at([e[0], cy + (e[1] - cy) * 0.93])}`;
  }
  return d;
}
