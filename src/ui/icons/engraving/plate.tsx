// Shared metals, inks and small pieces of scenery for the engraved line-art.
import type { ReactNode } from "react";
import { blade, circle, hatch, plume, polar, rays, roseFacets, star4, waxOutline, type PlumeSpec, type Pt } from "./geometry";

export const INK = "#07151A";
export const GOLD = "#C9A46A";
export const GOLD_HI = "#F1DDAE";
export const GOLD_LO = "#8A6A3B";

/** Drawing context: paint lookup plus level of detail. */
export interface Plate {
  /** Unique prefix for gradient and clip ids. */
  id: string;
  /** True when there is room for hatching (about 56 CSS px and up). */
  fine: boolean;
  /** Line-weight multiplier: small renderings need heavier cuts. */
  k: number;
}

type Paint = "gold" | "deep" | "pale" | "edge" | "wax" | "ground" | "glow" | "lamp";
export const paint = (p: Plate, name: Paint) => `url(#${p.id}${name})`;

export function PlateDefs({ p }: { p: Plate }) {
  return (
    <defs>
      <linearGradient id={`${p.id}gold`} x1=".1" y1="0" x2=".8" y2="1">
        <stop offset="0" stopColor="#F0DBA9" />
        <stop offset=".45" stopColor="#D6B67D" />
        <stop offset="1" stopColor="#A9854D" />
      </linearGradient>
      <linearGradient id={`${p.id}deep`} x1=".1" y1="0" x2=".8" y2="1">
        <stop offset="0" stopColor="#CFAE74" />
        <stop offset="1" stopColor="#80623A" />
      </linearGradient>
      <linearGradient id={`${p.id}pale`} x1="0" y1="0" x2=".7" y2="1">
        <stop offset="0" stopColor="#F6E8C6" />
        <stop offset="1" stopColor="#D3B47C" />
      </linearGradient>
      <linearGradient id={`${p.id}edge`} x1="0" y1="0" x2="100" y2="100" gradientUnits="userSpaceOnUse">
        <stop offset="0" stopColor="#F0DBA9" />
        <stop offset=".5" stopColor="#CDA96C" />
        <stop offset="1" stopColor="#A07C47" />
      </linearGradient>
      <radialGradient id={`${p.id}wax`} cx=".38" cy=".3" r=".8">
        <stop offset="0" stopColor="#C27A63" />
        <stop offset=".5" stopColor="#95493A" />
        <stop offset="1" stopColor="#5E2A20" />
      </radialGradient>
      <radialGradient id={`${p.id}ground`} cx=".48" cy=".4" r=".62">
        <stop offset="0" stopColor="#1B2F31" />
        <stop offset=".6" stopColor="#0E2024" />
        <stop offset="1" stopColor="#061317" />
      </radialGradient>
      <radialGradient id={`${p.id}glow`}>
        <stop offset="0" stopColor="#E9C98C" stopOpacity=".5" />
        <stop offset=".45" stopColor="#C9A46A" stopOpacity=".16" />
        <stop offset="1" stopColor="#C9A46A" stopOpacity="0" />
      </radialGradient>
      <radialGradient id={`${p.id}lamp`}>
        <stop offset="0" stopColor="#FFF6DA" stopOpacity=".95" />
        <stop offset=".5" stopColor="#FBE7B4" stopOpacity=".45" />
        <stop offset="1" stopColor="#F0DBA9" stopOpacity="0" />
      </radialGradient>
    </defs>
  );
}

/** Strokes clipped to a shape. Skipped entirely at small sizes. */
export function Hatched({ p, name, shape, lines, stroke = INK, width = 0.4, opacity = 0.5, dash }: { p: Plate; name: string; shape: string; lines: string; stroke?: string; width?: number; opacity?: number; dash?: string }) {
  if (!p.fine) return null;
  return (
    <>
      <clipPath id={`${p.id}${name}`}>
        <path d={shape} />
      </clipPath>
      <path d={lines} clipPath={`url(#${p.id}${name})`} fill="none" stroke={stroke} strokeWidth={width} strokeOpacity={opacity} strokeDasharray={dash} />
    </>
  );
}

/** Ink ground, faint radiating plate lines, brass rim. Contents are clipped to the rim. */
export function Disc({ p, glow = [50, 44], children }: { p: Plate; glow?: Pt; children: ReactNode }) {
  return (
    <>
      <PlateDefs p={p} />
      <clipPath id={`${p.id}disc`}>
        <circle cx="50" cy="50" r="47" />
      </clipPath>
      <circle cx="50" cy="50" r="48" fill={paint(p, "ground")} />
      <g clipPath={`url(#${p.id}disc)`} strokeLinecap="round" strokeLinejoin="round">
        {p.fine && <path d={rays(glow[0], glow[1], 12, 62, 120, 0.5)} stroke={GOLD} strokeWidth=".28" strokeOpacity=".18" />}
        <circle cx={glow[0]} cy={glow[1]} r="40" fill={paint(p, "glow")} opacity=".55" />
        {children}
      </g>
      {p.fine && <circle cx="50" cy="50" r="45.4" stroke={GOLD} strokeWidth=".4" strokeOpacity=".55" />}
      <circle cx="50" cy="50" r={p.fine ? 48.4 : 48} stroke={paint(p, "edge")} strokeWidth={p.fine ? 1.7 : 2.5} />
    </>
  );
}

const CLOUD_CREST = "M100 73C96 70 93 71.5 90 69.5C89 64 84 61.5 79 62.5C73 63.7 69.5 69 70 74.5C66 72.8 61.6 75.6 62 80.5C57.5 79 52.5 81 51 85C47 84.3 43 85 40 86.5";
const CLOUD_CURL = "M70 74.5C70.3 80 76 83.2 81 81.2C86.3 79 87 72.6 82.8 70.4C78.8 68.6 74.8 71.6 76 75.2C77 78 80.9 77.6 80.8 74.9";

/** Scrolling cloud bank rising from the lower right; pass a transform to mirror or move it. */
export function Cloud({ p, transform, scale = 1, dim = false }: { p: Plate; transform?: string; scale?: number; dim?: boolean }) {
  const w = (p.fine ? 1.25 : 2) / scale;
  return (
    <g transform={transform} opacity={dim ? 0.5 : 1} fill="none" stroke={paint(p, "edge")} strokeWidth={w}>
      <path d={`${CLOUD_CREST}L48 104H104Z`} fill="#0D2125" stroke="none" />
      <Hatched p={p} name={`c${transform?.length ?? 0}${dim ? "d" : ""}`} shape={`${CLOUD_CREST}L48 104H104Z`} lines={hatch(40, 60, 62, 42, 1.7, 8, 5)} stroke={GOLD} width={0.3} opacity={0.4} />
      <path d={CLOUD_CREST} />
      <path d={CLOUD_CURL} />
      <path d="M40 86.5C52 85.2 72 86.5 86 87.5" />
      {p.fine && <path d="M62 80.5C62.4 82.6 64.4 84 67 83.6M56 87.2C62 88.4 67 91 73 94M71 90.2C77 89.6 84 90.6 91 90" strokeWidth={w * 0.7} />}
    </g>
  );
}

export function Star({ p, x, y, r }: { p: Plate; x: number; y: number; r: number }) {
  return (
    <>
      {p.fine && <path d={rays(x, y, r * 0.5, r * 1.7, 16, 0.5)} stroke={GOLD} strokeWidth=".3" strokeOpacity=".5" />}
      <path d={star4(x, y, r, r * 1.2)} fill={paint(p, "pale")} />
    </>
  );
}

/** Small round wax seal pressed on a letter. */
export function WaxSeal({ p, x, y, r }: { p: Plate; x: number; y: number; r: number }) {
  return (
    <>
      <path d={waxOutline(x, y, r)} fill={paint(p, "wax")} stroke="#3B130E" strokeWidth={0.7 * p.k} />
      {r > 5 && <circle cx={x} cy={y} r={r * 0.66} fill="#7A382B" stroke="#D08C74" strokeOpacity=".75" strokeWidth={0.55 * p.k} />}
      {p.fine && r > 5 && <path d={star4(x, y, r * 0.42)} fill="#D79A80" fillOpacity=".85" />}
    </>
  );
}

/** Feather with lit and shaded vanes, barb strokes and a bright shaft. */
export function Feather({ p, spec, unit = 1 }: { p: Plate; spec: PlumeSpec; unit?: number }) {
  const f = plume(spec);
  return (
    <g strokeLinecap="round" strokeLinejoin="round" fill="none">
      <path d={f.vanes[0]} fill={paint(p, "gold")} />
      <path d={f.vanes[1]} fill={paint(p, p.fine ? "deep" : "gold")} />
      {p.fine && (
        <>
          <Hatched p={p} name="va" shape={f.vanes[0]} lines={f.barbs[0]} stroke="#6E5230" width={0.4 * unit} opacity={0.6} />
          <Hatched p={p} name="vb" shape={f.vanes[1]} lines={f.barbs[1]} stroke="#4D381E" width={0.4 * unit} opacity={0.55} />
        </>
      )}
      <path d={f.shaft(4.4 * unit)} fill={INK} />
      <path d={f.shaft(2.3 * unit * (p.fine ? 1 : 1.15))} fill={paint(p, "pale")} />
    </g>
  );
}

/** Eight-point compass rose with split facets. */
export function CompassRose({ p, cx, cy, r }: { p: Plate; cx: number; cy: number; r: number }) {
  const main = roseFacets(cx, cy, r, r * 0.21);
  const minor = roseFacets(cx, cy, r * 0.66, r * 0.14, 45);
  const edge = { stroke: INK, strokeWidth: r * 0.012 * p.k, strokeLinejoin: "bevel" as const };
  return (
    <>
      <path d={minor.lit} fill={GOLD} {...edge} />
      <path d={minor.shade} fill={GOLD_LO} {...edge} />
      <path d={main.shade} fill="#8F6E3F" {...edge} />
      <path d={main.lit} fill={paint(p, "pale")} {...edge} />
      <circle cx={cx} cy={cy} r={r * 0.105} fill={INK} />
      <circle cx={cx} cy={cy} r={r * 0.06} fill={GOLD_HI} />
    </>
  );
}

/** Graduated degree ring between two radii. */
export function DegreeRing({ p, cx, cy, r }: { p: Plate; cx: number; cy: number; r: number }) {
  const inner = r * 0.82;
  const marks = p.fine ? 72 : 24;
  let minor = "";
  let major = "";
  for (let i = 0; i < marks; i++) {
    const deg = (360 * i) / marks;
    const big = deg % 30 === 0;
    const [x0, y0] = polar(cx, cy, inner + (big ? 0 : r * 0.05), deg);
    const [x1, y1] = polar(cx, cy, r * 0.95, deg);
    const seg = `M${x0.toFixed(2)} ${y0.toFixed(2)}L${x1.toFixed(2)} ${y1.toFixed(2)}`;
    if (big) major += seg;
    else minor += seg;
  }
  return (
    <g fill="none" stroke={paint(p, "edge")}>
      <circle cx={cx} cy={cy} r={r} strokeWidth={p.fine ? 1.5 : 2.2} />
      <circle cx={cx} cy={cy} r={inner} strokeWidth={p.fine ? 0.6 : 0.9} strokeOpacity=".8" />
      <path d={minor} strokeWidth={p.fine ? 0.5 : 0.9} strokeOpacity=".75" />
      <path d={major} strokeWidth={p.fine ? 0.9 : 1.2} />
      {p.fine && <path d={circle(cx, cy, r * 0.42)} strokeWidth=".5" strokeOpacity=".6" />}
    </g>
  );
}

/** Five-petal plum blossom. */
export function Blossom({ p, x, y, r, turn = 0 }: { p: Plate; x: number; y: number; r: number; turn?: number }) {
  const petals = [0, 72, 144, 216, 288].map((d) => {
    const c = polar(x, y, r * 0.6, d + turn);
    return <circle key={d} cx={c[0].toFixed(2)} cy={c[1].toFixed(2)} r={(r * 0.42).toFixed(2)} fill={paint(p, "pale")} stroke={INK} strokeWidth={0.45 * p.k} />;
  });
  return (
    <>
      {petals}
      {p.fine && <path d={rays(x, y, r * 0.12, r * 0.62, 10, 0.4)} stroke="#6E5230" strokeWidth=".45" />}
      <circle cx={x} cy={y} r={r * 0.17} fill="#5B4223" />
    </>
  );
}

/** Leaf with a midrib and side veins. */
export function Leaf({ p, root, tip, width, bend = 0 }: { p: Plate; root: Pt; tip: Pt; width: number; bend?: number }) {
  const shape = blade(root, tip, width, bend);
  const mid: Pt = [(root[0] + tip[0]) / 2 - ((tip[1] - root[1]) / 24) * bend, (root[1] + tip[1]) / 2 + ((tip[0] - root[0]) / 24) * bend];
  const deg = (Math.atan2(tip[1] - root[1], tip[0] - root[0]) * 180) / Math.PI;
  return (
    <>
      <path d={shape} fill={paint(p, "deep")} stroke={INK} strokeWidth={0.6 * p.k} />
      <Hatched p={p} name={`l${Math.round(root[0] * 10)}${Math.round(tip[0] * 10)}`} shape={shape} lines={hatch(Math.min(root[0], tip[0]) - 4, Math.min(root[1], tip[1]) - 6, 34, 26, 1.7, deg + 48)} width={0.45} opacity={0.55} />
      <path d={`M${root[0]} ${root[1]}Q${mid[0].toFixed(1)} ${mid[1].toFixed(1)} ${tip[0]} ${tip[1]}`} stroke={GOLD_HI} strokeWidth={0.6 * p.k} fill="none" />
    </>
  );
}
