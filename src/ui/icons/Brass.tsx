// Original brass line-art: logo, avatar medallions, monogram seals, panel motifs.
// Drawn for 夜函 in the manner of a copper-plate engraving; no third-party marks.
// Geometry and scenery live in ./engraving; this file holds the public components.
import { useId } from "react";
import type { AvatarKind } from "../../bridge/types";
import { hatch, rays, star4, waxOutline } from "./engraving/geometry";
import { CompassRose, DegreeRing, Disc, Feather, GOLD, GOLD_HI, Hatched, INK, paint, PlateDefs, type Plate } from "./engraving/plate";
import { GLOW, SCENES } from "./engraving/scenes";

/** Hatching only appears from this size (design px) upwards; below it turns to mud. */
const FINE_FROM = 56;

/** Sizes are design px; the UI scales through the root font size (16 design px = 1rem). */
const rem = (px: number) => `${px / 16}rem`;

function usePlate(size: number, fineFrom = FINE_FROM): Plate {
  const id = useId();
  const fine = size >= fineFrom;
  return { id, fine, k: fine ? 1 : 1.45 };
}

/** Feather crossing an envelope — the app mark. */
export function LogoMark({ size = 28, title }: { size?: number; title?: string }) {
  const p = usePlate(size, 44);
  return (
    <svg className="mark" width={rem(size * (40 / 30))} height={rem(size)} viewBox="0 0 40 30" fill="none" role={title ? "img" : undefined} aria-label={title} aria-hidden={title ? undefined : true}>
      <PlateDefs p={p} />
      {/* envelope, its lines broken where the feather passes over */}
      <g stroke={GOLD} strokeWidth={p.fine ? 0.75 : 1} strokeLinecap="round" strokeLinejoin="round">
        <path d="M18.6 10.5H3.5A1.5 1.5 0 0 0 2 12V26A1.5 1.5 0 0 0 3.5 27.5H25.5A1.5 1.5 0 0 0 27 26V16.8" />
        <path d="M2.6 11.2L12.3 19.3M2.6 26.9L10.6 20M26.4 26.9L18.6 20.2" strokeWidth={p.fine ? 0.6 : 0.85} />
      </g>
      <Feather p={p} unit={0.42} spec={{ foot: [13.2, 23], bend: [20, 11.5], tip: [38.5, 1.5], width: [5.2, 5.4], from: 0.2, splits: [[0.3, 0.6], [0.24, 0.48, 0.7]], barbs: 20 }} />
    </svg>
  );
}

export const AVATAR_KINDS: AvatarKind[] = ["moon", "swallow", "envelope", "lantern", "raven", "key", "candle", "rose", "compass", "quill"];
export const AVATAR_LABEL: Record<AvatarKind, string> = {
  moon: "新月",
  swallow: "飞燕",
  envelope: "信封",
  lantern: "提灯",
  raven: "渡鸦",
  key: "钥匙",
  candle: "烛台",
  rose: "玫瑰",
  compass: "罗盘",
  quill: "羽笔",
};

/** Avatar inside a round brass medallion (engraved bookplate): the player's own picture, or a scene. */
export function Medallion({ kind, image, size = 42 }: { kind: AvatarKind; image?: string | null; size?: number }) {
  const p = usePlate(size);
  if (image)
    return (
      <svg className="medallion" width={rem(size)} height={rem(size)} viewBox="0 0 100 100" fill="none" aria-hidden="true">
        <Disc p={p}>
          <image href={image} x="3" y="3" width="94" height="94" preserveAspectRatio="xMidYMid slice" />
        </Disc>
      </svg>
    );
  const Scene = SCENES[kind];
  return (
    <svg className="medallion" width={rem(size)} height={rem(size)} viewBox="0 0 100 100" fill="none" aria-hidden="true">
      <Disc p={p} glow={GLOW[kind]}>
        <Scene p={p} />
      </Disc>
    </svg>
  );
}

/** Original channel monogram: a small engraved signet with the provider's initial. */
export function MonogramSeal({ text, size = 30 }: { text: string; size?: number }) {
  const p = usePlate(size, 38);
  const chars = [...text];
  const latin = /^[\x20-\x7e]+$/.test(text);
  const fs = chars.length >= 2 ? (latin ? 26 : 21) : latin ? 34 : 31;
  return (
    <svg className="seal" width={rem(size)} height={rem(size)} viewBox="0 0 60 60" fill="none" aria-hidden="true">
      <PlateDefs p={p} />
      <circle cx="30" cy="30" r="28" fill={paint(p, "ground")} />
      <circle cx="30" cy="30" r="27.4" stroke={paint(p, "gold")} strokeWidth={p.fine ? 2 : 2.5} />
      {p.fine && <path d={rays(30, 30, 22.8, 25.4, 60, 0)} stroke={GOLD} strokeWidth=".6" strokeOpacity=".8" />}
      <circle cx="30" cy="30" r="22.6" stroke={GOLD} strokeOpacity=".5" strokeWidth={p.fine ? 0.7 : 1} />
      <text x="30" y="30" dy=".36em" textAnchor="middle" fill={paint(p, "pale")} fontSize={fs} fontWeight={600} fontFamily='"Yehan Serif", "Source Han Serif SC", serif'>
        {text}
      </text>
    </svg>
  );
}

/** Compass rose for the 「选择渠道」 placeholder and panel header. */
export function CompassMark({ size = 42, framed = true }: { size?: number; framed?: boolean }) {
  const p = usePlate(size);
  const r = 36;
  const letter = { textAnchor: "middle" as const, fill: GOLD_HI, fontFamily: 'Georgia, "Yehan Serif", serif', fontWeight: 700 };
  const fs = p.fine ? 9.5 : 13;
  return (
    <svg className={framed ? "medallion" : "medallion mark"} width={rem(size)} height={rem(size)} viewBox="0 0 100 100" fill="none" aria-hidden="true">
      <PlateDefs p={p} />
      {framed ? (
        <>
          <circle cx="50" cy="50" r={r} fill={paint(p, "ground")} />
          <DegreeRing p={p} cx={50} cy={50} r={r} />
        </>
      ) : (
        <circle cx="50" cy="50" r="31" stroke={paint(p, "edge")} strokeWidth={p.fine ? 2.4 : 3} />
      )}
      <CompassRose p={p} cx={50} cy={50} r={framed ? 34.5 : 38} />
      <text x="50" y={p.fine ? 9.5 : 11} fontSize={fs} {...letter}>N</text>
      <text x="50" y="98" fontSize={fs} {...letter}>S</text>
      <text x="94.5" y="50" dy=".35em" fontSize={fs * 0.9} {...letter}>E</text>
      <text x="5.5" y="50" dy=".35em" fontSize={fs * 0.9} {...letter}>W</text>
    </svg>
  );
}

/** Engraved feather for the 「切换账号」 header. */
export function FeatherMark({ size = 30 }: { size?: number }) {
  const p = usePlate(size, 44);
  return (
    <svg className="mark" width={rem(size)} height={rem(size)} viewBox="0 0 64 64" fill="none" aria-hidden="true">
      <PlateDefs p={p} />
      <Feather p={p} unit={0.95} spec={{ foot: [7, 61], bend: [21, 35], tip: [59, 3], width: [13, 13], from: 0.2, splits: [[0.22, 0.42, 0.66], [0.13, 0.33, 0.58]], barbs: 32 }} />
    </svg>
  );
}

/** Four-petal diamond ornament for divider rules. */
export function Ornament({ width = 14 }: { width?: number }) {
  const petal = "M0 -1.7C-2.7 -3.3 -2.7 -5.6 0 -9.4C2.7 -5.6 2.7 -3.3 0 -1.7Z";
  return (
    <svg className="mark" width={rem(width)} height={rem(width)} viewBox="-10 -10 20 20" aria-hidden="true">
      {[0, 90, 180, 270].map((d) => (
        <g key={d} transform={`rotate(${d})`}>
          <path d={petal} fill={d % 180 ? GOLD : "#DCC08A"} />
          {width >= 24 && <path d="M0 -3V-7.5" stroke="#7A5C34" strokeWidth=".6" strokeLinecap="round" />}
        </g>
      ))}
      <circle r="1" fill={GOLD_HI} />
    </svg>
  );
}

const CRACK = "L64.4 52L61.3 60.5L64 64.5L59.8 68L62.8 74L60.4 78.5L61.2 88";

/** Open envelope with a broken wax seal — used only for the expired card. */
export function BrokenSealEnvelope({ width = 104 }: { width?: number }) {
  const p = usePlate(width, 64);
  const w = (n: number) => n * (p.fine ? 1 : 1.25);
  const line = { stroke: paint(p, "edge"), strokeWidth: w(1.05), strokeLinejoin: "round" as const };
  const panel = "#0C1C20";
  const left = "M8.5 34.5L56 62L10.5 89.5Z";
  const right = "M103 30.7L56 62L104 83Z";
  const wax = waxOutline(60, 68, 15.5, 0.07);
  const half = (side: "a" | "b") => (
    <g clipPath={`url(#${p.id}${side})`}>
      <path d={wax} fill={paint(p, "wax")} stroke="#3B130E" strokeWidth=".7" />
      <circle cx="60" cy="68" r="11" fill="#843F30" stroke="#4F1A12" strokeWidth=".9" />
      <path d="M50.5 72.5A10.5 10.5 0 0 1 66 59.5" stroke="#DE9C84" strokeOpacity=".8" strokeWidth=".7" fill="none" />
      <path d="M47.3 64A13.4 13.4 0 0 1 59 54.8M66 81A13.6 13.6 0 0 0 73.2 71" stroke="#E7AE97" strokeOpacity=".55" strokeWidth="1" fill="none" strokeLinecap="round" />
      <path d={star4(60, 68, 7)} fill="#B06652" stroke="#4F1A12" strokeWidth=".5" />
      {p.fine && <path d={rays(60, 68, 8, 10.2, 28, 0)} stroke="#C97C65" strokeWidth=".4" strokeOpacity=".8" />}
    </g>
  );
  return (
    <svg width={rem(width)} height={rem(width * 0.86)} viewBox="0 0 112 96" fill="none" aria-hidden="true">
      <PlateDefs p={p} />
      <clipPath id={`${p.id}a`}>
        <path d={`M40 48${CRACK}H40Z`} />
      </clipPath>
      <clipPath id={`${p.id}b`}>
        <path d={`M82 48${CRACK}H82Z`} />
      </clipPath>
      {/* inside of the envelope and raised flap */}
      <path d="M8.5 34.5L49 3Q52 .8 55.5 2.8L103 30.7L104 83L10.5 89.5Z" fill={panel} {...line} />
      <Hatched p={p} name="fl" shape="M8.5 34.5L49 3Q52 .8 55.5 2.8L103 30.7Z" lines={hatch(8, -4, 96, 42, 1.5, -2, -22)} stroke={GOLD} width={0.35} opacity={0.4} />
      {/* letter */}
      <path d="M18.5 62L17.8 24.8Q17.8 24 18.8 24L93.6 18.6Q94.6 18.6 94.6 19.6L95.5 62Z" fill="#A08C62" stroke={paint(p, "pale")} strokeWidth={w(0.9)} />
      <Hatched p={p} name="lt" shape="M18 24L94.5 18.6L95 62H18Z" lines={hatch(18, 18, 78, 42, 1.2, -4)} stroke="#5E4E30" width={0.3} opacity={0.45} />
      <path d="M28.5 32.7L85 28.6M28.8 39.2L83 35.3M36 45.3L76 42.5M46 51.2L68 49.7" stroke="#F3E2B8" strokeWidth={w(0.9)} strokeLinecap="round" />
      {/* pocket */}
      <path d={left} fill={panel} />
      <path d={right} fill={panel} />
      <Hatched p={p} name="pl" shape={left} lines={hatch(6, 34, 50, 56, 1.6, 62, 9)} stroke={GOLD} width={0.35} opacity={0.3} />
      <Hatched p={p} name="pr" shape={right} lines={hatch(56, 30, 50, 56, 1.6, 116, -9)} stroke={GOLD} width={0.35} opacity={0.3} />
      <path d="M10.5 89.5L56 58L104 83Z" fill="#0F2226" {...line} />
      <Hatched p={p} name="pb" shape="M10.5 89.5L56 58L104 83Z" lines={hatch(10, 58, 94, 32, 1.7, -4, -12)} stroke={GOLD} width={0.35} opacity={0.26} />
      <path d="M8.5 34.5L56 62L103 30.7" {...line} />
      <path d="M8.5 34.5L10.5 89.5L104 83L103 30.7" {...line} />
      {/* wax seal in two halves, with fallen chips */}
      <path d={waxOutline(60.8, 69.4, 16.6, 0.07)} fill={INK} fillOpacity=".92" />
      <g transform="translate(-1.3 0) rotate(-3 60 68)">{half("a")}</g>
      <g transform="translate(1.8 .6) rotate(5 60 68)">{half("b")}</g>
      <g fill={paint(p, "wax")} stroke="#D08C74" strokeWidth=".45" strokeLinejoin="round">
        <path d="M58 94L62 90.3L66.5 93.5Q62 95.8 58 94Z" />
        <path d="M72.5 88.6L77 84.3L82 88Q77.5 90.2 72.5 88.6Z" />
        <path d="M68.5 86l1.9-1.3l1 1.7z" />
      </g>
    </svg>
  );
}
