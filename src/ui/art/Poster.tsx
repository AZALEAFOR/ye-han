// The picture on an account's card: a small poster of plain shapes around its sign. Colours are in
// posters.css, one set per theme, and change smoothly with it.
import { memo, useId, type JSX } from "react";
import type { AvatarKind } from "../../bridge/types";
import { MOTIF } from "./motifs";

/** "isle" is for logins without an account of their own. */
export type PosterKind = AvatarKind | "isle";

/** Two rings of light around the middle of the picture. */
const Rings = ({ r = 420 }: { r?: number }) => (
  <>
    <circle className="p-b" cx="826" cy="272" r={r} />
    <circle className="p-c" cx="826" cy="272" r={r * 0.67} />
  </>
);
const Hills = () => (
  <>
    <path className="p-d" d="M0 566C170 498 300 520 452 556S760 470 900 478s170 40 220 34V700H0Z" />
    <path className="p-e" d="M0 640c210-70 380-22 560-16s360-86 560-52V700H0Z" />
  </>
);
const Sign = ({ kind, x, y, size, turn = 0 }: { kind: AvatarKind; x: number; y: number; size: number; turn?: number }) => (
  <g className="p-hi" transform={`translate(${x} ${y}) rotate(${turn}) scale(${size / 100}) translate(-50 -50)`}>
    {MOTIF[kind]}
  </g>
);

function Moon() {
  const id = useId();
  return (
    <>
      <circle className="p-b" cx="826" cy="262" r="430" />
      <circle className="p-c" cx="826" cy="262" r="290" />
      <clipPath id={id}>
        <circle cx="826" cy="262" r="168" />
      </clipPath>
      <circle className="p-hi" cx="826" cy="262" r="164" />
      <g clipPath={`url(#${id})`}>
        <circle className="p-c p-shade" cx="826" cy="262" r="152" />
      </g>
      <Hills />
    </>
  );
}

function Envelope() {
  const id = useId();
  return (
    <>
      <clipPath id={id}>
        <rect x="-330" y="-214" width="660" height="428" rx="40" />
      </clipPath>
      <g transform="translate(860 214) rotate(-11)" clipPath={`url(#${id})`}>
        <rect className="p-b" x="-330" y="-214" width="660" height="428" />
        <path className="p-c" d="M-345 220-46-14a74 74 0 0 1 92 0L345 220Z" />
        <path className="p-d" d="M-345-220H345L52 34a84 84 0 0 1-104 0Z" />
        <circle className="p-hi" cx="0" cy="36" r="62" />
        <path className="p-e" d="M10 5a33 33 0 1 0 23 50A28 28 0 0 1 10 5Z" />
      </g>
    </>
  );
}

const SCENE: Record<PosterKind, () => JSX.Element> = {
  moon: Moon,
  envelope: Envelope,
  isle: () => (
    <>
      <circle className="p-hi" cx="934" cy="170" r="72" />
      <path className="p-d" d="M400 520C540 420 640 300 706 238c26-24 48-22 72 4 34 38 52 84 96 104 70 30 160 80 246 174Z" />
      <path className="p-e" d="M620 520c110-70 156-192 210-210s66 20 96 50 120 80 194 160Z" />
      <rect className="p-b" x="260" y="452" width="1100" height="86" rx="43" />
      <rect className="p-c" x="-60" y="540" width="1300" height="220" rx="60" />
    </>
  ),
  candle: () => (
    <>
      <Rings />
      <circle className="p-d" cx="826" cy="286" r="156" />
      <path className="p-hi" d="M826 156c14 68 84 98 84 176a84 84 0 0 1-168 0c0-40 22-62 40-90 8 20 18 30 30 34-6-44-6-84 14-120Z" />
      <path className="p-e" d="M764 446h124a22 22 0 0 1 22 22V700H742V468a22 22 0 0 1 22-22Z" />
    </>
  ),
  swallow: () => (
    <>
      <circle className="p-b" cx="800" cy="330" r="330" />
      <circle className="p-c" cx="800" cy="330" r="214" />
      <Sign kind="swallow" x={850} y={222} size={290} turn={-6} />
      <Sign kind="swallow" x={584} y={330} size={120} turn={10} />
      <Hills />
    </>
  ),
  lantern: () => (
    <>
      <Rings r={450} />
      <circle className="p-d" cx="826" cy="312" r="190" />
      <rect className="p-hi" x="820" y="-10" width="12" height="120" />
      <Sign kind="lantern" x={826} y={280} size={370} />
    </>
  ),
  raven: () => (
    <>
      <circle className="p-c" cx="850" cy="250" r="226" />
      <g transform="translate(800 400) scale(6.300) translate(-50 -50)" className="p-d">
        {MOTIF.raven}
      </g>
      <circle className="p-hi" cx="888" cy="287" r="26" />
    </>
  ),
  key: () => (
    <>
      <Rings />
      <Sign kind="key" x={836} y={282} size={360} />
    </>
  ),
  rose: () => (
    <>
      <Rings />
      <path className="p-d" d="M808 420c-8 120 0 200 24 290h40c-24-96-30-180-24-290Z" />
      <path className="p-e" d="M856 588c20-70 78-104 160-100-10 70-66 112-160 100Z" />
      <Sign kind="rose" x={826} y={268} size={370} />
    </>
  ),
  compass: () => (
    <>
      <Rings r={440} />
      <Sign kind="compass" x={826} y={276} size={400} />
    </>
  ),
  quill: () => (
    <>
      <circle className="p-c" cx="840" cy="262" r="236" />
      <path className="p-b" d="M0 700V610C260 560 560 640 1120 500V700Z" />
      <Sign kind="quill" x={846} y={282} size={450} />
    </>
  ),
};

export const Poster = memo(function Poster({ kind }: { kind: PosterKind }) {
  const Shapes = SCENE[kind];
  return (
    <svg className={`poster k-${kind}`} viewBox="0 0 1120 700" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <rect className="p-a" width="1120" height="700" />
      <Shapes />
    </svg>
  );
});
