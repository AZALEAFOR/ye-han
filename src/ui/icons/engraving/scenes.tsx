// The ten avatar scenes, drawn on a 100×100 plate inside a medallion.
import type { JSX } from "react";
import type { AvatarKind } from "../../../bridge/types";
import { blade, circle, hatch, petal, rays, sector, star4, type Pt } from "./geometry";
import { Blossom, Cloud, CompassRose, DegreeRing, Feather, GOLD, GOLD_HI, GOLD_LO, Hatched, INK, Leaf, paint, Star, WaxSeal, type Plate } from "./plate";

type Scene = (props: { p: Plate }) => JSX.Element;

const CRESCENT = "M51.8 17.3A27 27 0 1 0 72.6 56A22.4 22.4 0 1 1 51.8 17.3Z";
/** Contour strokes that follow the crescent from its outer to its inner limb. */
const CRESCENT_LINES = Array.from({ length: 9 }, (_, i) => {
  const f = (i + 1) / 10;
  return circle(48.9 + 10 * f, 44 - 5 * f, 27 - 4.4 * f);
}).join("");

const Moon: Scene = ({ p }) => (
  <>
    <Cloud p={p} dim transform="translate(103 -7) scale(-1 1)" />
    <path d={CRESCENT} fill={paint(p, "gold")} stroke={INK} strokeWidth="1" />
    <Hatched p={p} name="mn" shape={CRESCENT} lines={CRESCENT_LINES} stroke="#6E5230" width={0.45} opacity={0.6} dash="7 1.4 3 2.2 11 1.8" />
    {p.fine && (
      <>
        <path
          d="M30.5 38h.01M33 33h.01M29 45h.01M33.5 47h.01M31 52h.01M36 57h.01M40 60h.01M38 63.5h.01M45 65h.01M50 66.5h.01M55 64.5h.01M34 41h.01M37 28h.01M41 24.5h.01M60 64h.01M43 62.2h.01M27 41h.01"
          stroke="#5B4223"
          strokeWidth=".9"
        />
        <g fill="#7A5C34" fillOpacity=".5">
          <ellipse cx="34.5" cy="36.5" rx="1.5" ry="2" />
          <ellipse cx="32" cy="48.5" rx="2.1" ry="1.7" />
          <ellipse cx="41.5" cy="60.5" rx="1.9" ry="1.3" />
          <ellipse cx="51.5" cy="65" rx="1.4" ry=".9" />
        </g>
      </>
    )}
    <path d="M51.8 17.3A27 27 0 0 0 30 63" stroke={GOLD_HI} strokeWidth={0.9 * p.k} fill="none" />
    <Star p={p} x={69.5} y={32} r={p.fine ? 7.5 : 8.5} />
    {p.fine && <path d="M80 49h.01M59 23h.01M83 40h.01M20 28h.01M60 43h.01" stroke={GOLD} strokeWidth="1" />}
    <Cloud p={p} transform="translate(2 2)" />
    <Cloud p={p} transform="translate(68 28) scale(-.68 .68)" scale={0.68} />
  </>
);

const NEAR_WING: [Pt, Pt, number][] = [
  [[44, 52], [58, 54], 1.9],
  [[45, 51], [64.5, 50.5], 2.1],
  [[46, 49], [70.5, 46], 2.2],
  [[48, 46.5], [75.5, 41], 2.2],
  [[50, 43.5], [80, 35.5], 2.1],
  [[52, 40.5], [84, 29], 2],
];
const FAR_WING: [Pt, Pt, number][] = [
  [[39, 48], [49.5, 43.5], 1.7],
  [[38, 45], [51.5, 37], 1.8],
  [[37, 42], [52, 30], 1.8],
  [[36, 39], [51.5, 23], 1.7],
];

const Swallow: Scene = ({ p }) => {
  const cut = { stroke: INK, strokeWidth: 0.75 * p.k };
  const body = "M20.5 48C24 50 26.5 52 28.5 55.5C32 61.5 36 64.5 43 64.5C51 64.5 58 61.5 66 62C64 59.5 62.5 58 61 56.5C54 52.4 47 49.5 41 49.5C34 49 27 47 20.5 48Z";
  return (
    <>
      <Cloud p={p} dim transform="translate(4 4)" />
      {FAR_WING.map(([a, b, w]) => (
        <path key={b[1]} d={blade(a, b, w, 1)} fill={paint(p, "deep")} {...cut} />
      ))}
      <path d="M41 50C35.5 46 33.5 38 36 30.5C38 24 43 18 48.6 13C45.6 20 42.6 27 41.8 33C41 39 42.5 45 44 50Z" fill={paint(p, "gold")} {...cut} />
      <path d={blade([57, 57.5], [87, 46.5], 1.7, 3.6)} fill={paint(p, "gold")} {...cut} />
      <path d={blade([57, 60.5], [88, 67.5], 1.9, -1.6)} fill={paint(p, "pale")} {...cut} />
      <path d={body} fill={paint(p, "pale")} {...cut} />
      <Hatched p={p} name="sb" shape={body} lines={hatch(24, 46, 64, 24, 1.5, 24, -5)} stroke="#6E5230" width={0.4} opacity={0.45} />
      {/* dark cap and nape, outlined in gold */}
      <path d="M15.5 46.8C19.5 46.6 22 45.2 25 44.2C30.5 42.6 36.5 45.2 41.5 50C36.5 50.8 31.5 50 27.5 49.4C24 48.9 20 48.6 15.5 46.8Z" fill="#12262A" stroke={paint(p, "edge")} strokeWidth={0.65 * p.k} />
      <circle cx="27.2" cy="46.7" r={p.fine ? 0.8 : 1.2} fill={GOLD_HI} />
      {NEAR_WING.map(([a, b, w]) => (
        <path key={b[0]} d={blade(a, b, w, -0.6)} fill={paint(p, "gold")} {...cut} />
      ))}
      <path d="M40.5 53.5C43 45 49 38 57 33C66 27.6 76 25 86 19C80 27 72 31.5 63.5 36.5C55 41.5 50.5 47 48.5 54C46 55.5 43 55 40.5 53.5Z" fill={paint(p, "pale")} {...cut} />
      {p.fine && (
        <>
          <path d="M43.5 52.5C46.5 44.5 52 38.6 60 34C67 30 74 27.6 80 24M46 53C48.6 46.4 53.6 41 61 36.4" stroke="#7A5C34" strokeWidth=".5" fill="none" />
          <path d="M38 47C36.6 41 37 34 39.6 28.4C41.2 24.6 43.6 20.6 46 17" stroke="#7A5C34" strokeWidth=".5" fill="none" />
        </>
      )}
      <Cloud p={p} transform="translate(100 1) scale(-1 1)" />
    </>
  );
};

const Envelope: Scene = ({ p }) => {
  const cut = { stroke: INK, strokeWidth: 1.05 * p.k };
  return (
    <>
      <Star p={p} x={30} y={24} r={p.fine ? 4.2 : 5} />
      <Cloud p={p} dim transform="translate(0 4)" />
      <g transform="translate(51 48) rotate(-12)">
        <path d="M-30 -14.5H35.5V21H-30Z" fill="#030B0E" fillOpacity=".55" />
        <path d="M-33.5 -18H33.5V18H-33.5Z" fill={paint(p, "gold")} />
        <path d="M-33.5 18L-7 -1L0 4L7 -1L33.5 18Z" fill={paint(p, "pale")} {...cut} />
        <Hatched p={p} name="ea" shape="M-33.5 -18L-7 -1L-33.5 18Z" lines={hatch(-34, -18, 30, 36, 1.35, 64)} stroke="#6E5230" width={0.4} opacity={0.55} />
        <Hatched p={p} name="eb" shape="M33.5 -18L7 -1L33.5 18Z" lines={hatch(4, -18, 30, 36, 1.35, 64)} stroke="#6E5230" width={0.4} opacity={0.75} />
        <path d="M-33.5 -18H33.5L3 4.5Q0 6.5 -3 4.5Z" fill={paint(p, "gold")} {...cut} />
        <Hatched p={p} name="ec" shape="M-33.5 -18H33.5L0 6Z" lines={hatch(-34, -18, 68, 24, 1.5, 0, 9)} stroke="#6E5230" width={0.35} opacity={0.45} />
        <path d="M-33.5 -18H33.5V18H-33.5Z" fill="none" stroke={paint(p, "pale")} strokeWidth={0.95 * p.k} />
        <WaxSeal p={p} x={0} y={3.4} r={p.fine ? 8.2 : 9} />
      </g>
      <Cloud p={p} transform="translate(100 3) scale(-1 1)" />
    </>
  );
};

const LANTERN = "M41 27.5C35 29 31.5 33 31.5 38V55C31.5 60 35 64 41 65.5H57C63 64 66.5 60 66.5 55V38C66.5 33 63 29 57 27.5Z";

const Lantern: Scene = ({ p }) => (
  <>
    <circle cx="49" cy="47" r="38" fill={paint(p, "glow")} />
    {p.fine && <path d={rays(49, 47, 21, 34, 48, 0.6)} stroke={GOLD} strokeWidth=".35" strokeOpacity=".5" />}
    {/* plum branch */}
    <g fill="none" stroke={paint(p, "edge")}>
      <path d="M96 40C91 49 92 60 84 68C76 75 68 78 60 87" strokeWidth={1.7 * p.k} />
      <path d="M84 68C89 67 93 68 98 66M81 53C82 47 79 44 80 38M80 43L84 39.5" strokeWidth={0.9 * p.k} />
      {p.fine && <path d="M70 93C76 88 80 82 88 78M94 47C90 54 90.4 61 84.6 66" strokeWidth=".7" />}
    </g>
    <path d="M49 2V22" stroke={paint(p, "edge")} strokeWidth={1 * p.k} />
    <path d="M49 17.5l1.8 2.6L49 22.8l-1.8-2.7z" fill={GOLD_HI} />
    <path d={LANTERN} fill={paint(p, "gold")} />
    <ellipse cx="49" cy="47" rx="19" ry="21" fill={paint(p, "lamp")} />
    <Hatched p={p} name="ln" shape="M31.5 27H41V66H31.5ZM57 27H67V66H57Z" lines={hatch(30, 26, 38, 42, 1.3, 90)} stroke="#6E5230" width={0.4} opacity={0.6} />
    <g stroke="#1A1B14" strokeWidth={1.15 * p.k} fill="none">
      <path d="M45 27.5C41.5 34 41.5 59 45 65.5M53 27.5C56.5 34 56.5 59 53 65.5" />
      <path d="M42.5 27.5C34.8 34 34.8 59 42.5 65.5M55.5 27.5C63.2 34 63.2 59 55.5 65.5" strokeWidth={(p.fine ? 0.95 : 0.8) * p.k} />
    </g>
    {p.fine && <path d="M49 40c-2 3-3 4.7-3 6.7a3 3 0 0 0 6 0c0-2-1-3.7-3-6.7z" fill="#FFF7DF" />}
    <path d={LANTERN} fill="none" stroke={paint(p, "pale")} strokeWidth={0.8 * p.k} />
    <g fill={paint(p, "gold")} stroke={INK} strokeWidth={0.7 * p.k}>
      <path d="M40.5 23H57.5V27.8H40.5ZM40.5 65.2H57.5V70H40.5Z" />
      <path d="M49 70V74M46.8 76.5a2.2 2.2 0 1 0 4.4 0a2.2 2.2 0 1 0-4.4 0" />
      <path d="M47 79H51L53.2 93.5H44.8Z" />
    </g>
    {p.fine && <path d="M47.8 80L46.6 93M49 80V93M50.2 80L51.4 93" stroke="#4D381E" strokeWidth=".5" />}
    <Blossom p={p} x={81} y={56} r={p.fine ? 8 : 9} turn={8} />
    <Blossom p={p} x={70} y={76} r={p.fine ? 7 : 8} turn={-14} />
    {p.fine && <Blossom p={p} x={87.5} y={71.5} r={4.2} turn={30} />}
  </>
);

const RAVEN = "M22.5 39.5C25.5 34.5 30 31.6 35 30.5C37 24.5 43 21.2 49.5 22.5C56 23.8 60 28.5 63 34.5C70.5 39 75.5 46 79 55C82 63 84.5 70 88 77.5L83 75.5L83.8 82L78.5 77L77.5 83C73.5 78 70 75.5 65.5 73.5C58.5 75.5 51.5 72.5 46.5 66C41.5 59.5 39.8 51.5 41 45.5C40 42.5 38.5 41 36 40.3C31.5 40.2 27 38.6 22.5 39.5Z";
const RAVEN_WING: [Pt, Pt][] = [
  [[60, 41], [85.5, 75.5]],
  [[57, 43], [80.5, 75.5]],
  [[55, 46], [75.5, 74.5]],
  [[53, 49], [70, 72]],
  [[52, 52], [64, 68.5]],
];

const Raven: Scene = ({ p }) => (
  <>
    {/* the moon behind the messenger */}
    <circle cx="48" cy="42" r="31" fill={paint(p, "gold")} />
    <Hatched p={p} name="rm" shape={circle(48, 42, 31)} lines={hatch(17, 11, 62, 62, 1.5, -18, 8)} stroke="#6E5230" width={0.35} opacity={0.5} dash="9 1.5 4 2.5" />
    <circle cx="48" cy="42" r="31" stroke={GOLD_HI} strokeWidth={0.8 * p.k} />
    <Cloud p={p} dim transform="translate(100 -2) scale(-1 1)" />
    {/* gate post */}
    <path d="M51 100V91L48.5 88.5V86L46.5 84.5V81.5H70.5V84.5L68.5 86V88.5L66 91V100Z" fill={paint(p, "gold")} stroke={INK} strokeWidth={0.8 * p.k} />
    <Hatched p={p} name="rp" shape="M46.5 81.5H70.5V84.5L66 91V100H51V91Z" lines={hatch(59, 80, 12, 20, 1.2, 90)} stroke="#4D381E" width={0.45} opacity={0.7} />
    <path d="M47 84.6H70M49 88.4H68M51 91H66" stroke="#4D381E" strokeWidth={0.6 * p.k} />
    <path d={RAVEN} fill="#0B1A1F" stroke={INK} strokeWidth=".8" />
    <path d="M88 77.5L83 75.5L83.8 82L78.5 77L77.5 83C73.5 78 70 75.5 65.5 73.5C58.5 75.5 51.5 72.5 46.5 66" stroke={GOLD} strokeOpacity=".75" strokeWidth={0.6 * p.k} />
    <Hatched p={p} name="rv" shape="M41 45L58 30L56 74L46 66Z" lines={hatch(38, 28, 24, 46, 2, 58, 5)} stroke={GOLD} width={0.4} opacity={0.55} dash="3 1.6" />
    {RAVEN_WING.map(([a, b]) => (
      <path key={b[0]} d={blade(a, b, p.fine ? 3.2 : 3.6, -3)} fill="#10242A" stroke={paint(p, "edge")} strokeWidth={0.65 * p.k} />
    ))}
    {p.fine && (
      <g stroke={GOLD} fill="none">
        <path d="M57 41.5c2.5-.5 4.5 0 6 1.8M55 45.5c3-.8 5.5-.2 7 1.8M61 45c2.5-.4 4.8.4 6 2.4M54 50c3-.9 5.8-.2 7.2 2M60.5 50c2.8-.4 5 .4 6.3 2.6M66 48.5c2.2 0 4 1 4.8 3M54.5 55c2.8-.6 5 .2 6.4 2.2" strokeWidth=".6" />
        <path d="M47 26.5l3.5 1.8M50 30l3.6 2M46.5 34l3 2.6M51.5 34.5l3 2.5M45 39l2.4 2.8M50 39.5l2.5 2.6" strokeWidth=".5" strokeOpacity=".8" />
        <path d="M25 38.2C29 36.4 33 36 38 36.4" strokeWidth=".55" />
      </g>
    )}
    <g stroke={INK} strokeWidth={2.6 * p.k} fill="none">
      <path d="M56.5 73L55 81M62 73L62.5 81" />
    </g>
    <path d="M56.5 73.5L55 81M62 73.5L62.5 81M51.5 82.2L55 80.5L58 82.2M59.5 82.2L62.5 80.5L66 82.2" stroke={GOLD} strokeWidth={0.9 * p.k} fill="none" />
    {/* rim light along the back */}
    <path d="M36 29.6C38.5 24.3 44 21.6 49.5 22.8C55 24 58.2 29 60.2 34.6C69 38.5 75 46 79 56C83 66 88 75 92.5 84" stroke={GOLD_HI} strokeWidth={0.7 * p.k} fill="none" />
    <circle cx="42.5" cy="30" r={p.fine ? 1.7 : 2.2} fill={GOLD_HI} />
    <circle cx="42.5" cy="30" r=".8" fill={INK} />
    {/* the letter */}
    <g transform="translate(23 50) rotate(-20)">
      <path d="M-12 -8H12V8H-12Z" fill={paint(p, "pale")} stroke={INK} strokeWidth={0.9 * p.k} />
      <path d="M-12 -8L0 1.5L12 -8M-12 8L-3 -1M12 8L3 -1" stroke="#4D381E" strokeWidth={0.6 * p.k} fill="none" />
      <path d="M-.8 3L-3 13L-.5 11.5L1 14L1.8 3Z" fill="#8E3527" />
      <WaxSeal p={p} x={0} y={1.5} r={p.fine ? 3 : 3.8} />
    </g>
  </>
);

const Key: Scene = ({ p }) => {
  const cut = { stroke: INK, strokeWidth: 0.8 * p.k };
  const lobes: Pt[] = [[-9, -24], [9, -24], [0, -35]];
  return (
    <>
      <Star p={p} x={73} y={30} r={p.fine ? 6.5 : 7.5} />
      <Cloud p={p} dim transform="translate(3 6)" />
      <g transform="translate(47 47) rotate(-43)">
        {/* bit */}
        <path d="M2 19H15V23.5H11V27H15V36H10.5V32H7V36H2Z" fill={paint(p, "gold")} {...cut} />
        <Hatched p={p} name="kb" shape="M2 19H15V23.5H11V27H15V36H10.5V32H7V36H2Z" lines={hatch(0, 18, 16, 20, 1.3, 45)} stroke="#5B4223" width={0.45} opacity={0.7} />
        {/* shank */}
        <path d="M-2.7 -14H2.7V40Q0 43 -2.7 40Z" fill={paint(p, "deep")} {...cut} />
        <path d="M-1 -12V39" stroke={GOLD_HI} strokeWidth={1.1 * p.k} />
        {/* bow: three pierced lobes around a small rosette */}
        {lobes.map(([x, y]) => (
          <g key={x}>
            <circle cx={x} cy={y} r="8.2" fill={paint(p, "gold")} {...cut} />
            <circle cx={x} cy={y} r="4" fill="#0E2024" {...cut} />
            {p.fine && <circle cx={x} cy={y} r="6.2" fill="none" stroke="#5B4223" strokeWidth=".5" strokeDasharray="1 .9" />}
            <path d={`M${x - 7} ${y - 2}A7.3 7.3 0 0 1 ${x + 1} ${y - 7.2}`} stroke="#FFF3CF" strokeWidth={0.8 * p.k} fill="none" />
          </g>
        ))}
        <circle cx="0" cy="-26.5" r="4.6" fill={paint(p, "pale")} {...cut} />
        {p.fine && <path d={star4(0, -26.5, 3)} fill="#5B4223" />}
        {/* collars */}
        <g fill={paint(p, "pale")} {...cut}>
          <rect x="-5.5" y="-16.5" width="11" height="4" rx="1.5" />
          <rect x="-4.4" y="-11.5" width="8.8" height="2.8" rx="1.2" />
          <rect x="-4.4" y="13" width="8.8" height="3" rx="1.2" />
        </g>
      </g>
      <Cloud p={p} transform="translate(98 9) scale(-1 1)" />
    </>
  );
};

const Candle: Scene = ({ p }) => {
  const cut = { stroke: INK, strokeWidth: 0.8 * p.k };
  return (
    <>
      <circle cx="47" cy="25" r="36" fill={paint(p, "glow")} />
      <path d={rays(47, 25, 13, p.fine ? 25 : 21, p.fine ? 40 : 16, 0.45)} stroke={GOLD} strokeWidth={0.5 * p.k} strokeOpacity=".65" />
      <Cloud p={p} dim transform="translate(4 -2)" />
      {/* ring handle */}
      <path d="M66 73C72 65 84 67 83.5 74.5C83 81 73 82 67 79" stroke={INK} strokeWidth="6" fill="none" />
      <path d="M66 73C72 65 84 67 83.5 74.5C83 81 73 82 67 79" stroke={paint(p, "gold")} strokeWidth="3.4" fill="none" />
      {/* dish */}
      <path d="M20 76C22 85 34 89 47 89S72 85 74 76Z" fill={paint(p, "deep")} {...cut} />
      <Hatched p={p} name="cd" shape="M20 76C22 85 34 89 47 89S72 85 74 76Z" lines={hatch(20, 74, 54, 16, 1.2, 0, 7)} width={0.4} opacity={0.6} />
      <ellipse cx="47" cy="76" rx="27" ry="6" fill={paint(p, "gold")} {...cut} />
      <ellipse cx="47" cy="76" rx="22" ry="4.2" fill="#6E5230" fillOpacity=".7" />
      <path d="M36 66H58L56 77C52 79 42 79 38 77Z" fill={paint(p, "gold")} {...cut} />
      <ellipse cx="47" cy="66" rx="11.5" ry="3" fill={paint(p, "pale")} {...cut} />
      {/* candle with runs of wax */}
      <path d="M39 42C39 39.5 42 38.5 47 38.5S55 39.5 55 42V65.5C52 67.5 42 67.5 39 65.5Z" fill={paint(p, "pale")} {...cut} />
      <Hatched p={p} name="cc" shape="M48 38H55V67H48Z" lines={hatch(46, 38, 10, 30, 1.15, 90)} stroke="#6E5230" width={0.45} opacity={0.65} />
      <path d="M38.5 42.5C39.5 37.5 54.5 37.5 55.5 42.5C56.5 48 55.5 51 54 51S52 46.5 50.5 46.5S49.5 57 47.5 57S46.5 47.5 44.5 47.5S43.5 52.5 41.5 52.5S37.5 48 38.5 42.5Z" fill="#F8ECCB" {...cut} />
      <path d="M47 40V33" stroke="#2A1D10" strokeWidth={1.2 * p.k} />
      <path d="M47.5 8.5C41.5 18 39 23 40 29C41 33.5 44 36 47.2 36S53.5 33.5 54.2 29C55.2 23 51 17.5 47.5 8.5Z" fill={paint(p, "gold")} />
      <path d="M47.3 17C44 23 43 26 43.6 29.5C44.2 32.5 45.5 34 47.2 34S50.4 32.5 50.8 29.5C51.2 26 49.5 22.5 47.3 17Z" fill="#FFF7DF" />
      {/* a moth at the flame */}
      <g transform="translate(75 38) rotate(-38)">
        <path d="M-1 1C-5 1.5 -8.5 4 -8 7.5C-4.5 9.5 -1 6.5 0 3C1 6.5 4.5 9.5 8 7.5C8.5 4 5 1.5 1 1Z" fill={paint(p, "deep")} {...cut} />
        <path d="M-1 1.5C-3 -4 -8 -8 -13.5 -7.5C-13.5 -2.5 -9 2.5 -1 3ZM1 1.5C3 -4 8 -8 13.5 -7.5C13.5 -2.5 9 2.5 1 3Z" fill={paint(p, "pale")} {...cut} />
        {p.fine && <path d="M-2.5 .5L-11.5 -5.5M-3 1.5L-11 -2.5M2.5 .5L11.5 -5.5M3 1.5L11 -2.5M-2 3L-6 6.5M2 3L6 6.5" stroke="#5B4223" strokeWidth=".45" />}
        {p.fine && <path d="M-7.2 -3.3h.01M7.2 -3.3h.01" stroke="#3E2C16" strokeWidth="1.7" />}
        <path d="M-.4 -1.5C-1.5 -4 -3 -5.5 -4.5 -6M.4 -1.5C1.5 -4 3 -5.5 4.5 -6" stroke={GOLD_HI} strokeWidth={0.45 * p.k} fill="none" />
        <ellipse cx="0" cy="2.5" rx="1.5" ry="4.2" fill={GOLD_HI} {...cut} />
      </g>
    </>
  );
};

/** Petal whorls from the outside in: radius, count, turn, half-spread, centre height.
 *  The centre climbs with each whorl, so the bloom tilts towards the viewer. */
const WHORLS = [
  [30, 5, 38, 50, 40],
  [22.5, 4, 80, 58, 37.8],
  [15.5, 3, 25, 72, 36],
  [10, 3, 95, 72, 34.8],
  [6, 2, 40, 100, 34],
] as const;

const Rose: Scene = ({ p }) => (
  <>
    <defs>
      {WHORLS.map(([r, , , , cy], i) => (
        <radialGradient key={r} id={`${p.id}w${i}`} gradientUnits="userSpaceOnUse" cx="50" cy={cy} r={r}>
          <stop offset=".42" stopColor="#3B2A15" />
          <stop offset=".68" stopColor="#967344" />
          <stop offset=".9" stopColor="#D8B981" />
          <stop offset="1" stopColor="#F3E0B2" />
        </radialGradient>
      ))}
    </defs>
    <Cloud p={p} dim transform="translate(4 6)" />
    <Cloud p={p} dim transform="translate(96 10) scale(-1 1)" />
    <path d="M50 60C52 72 49 82 44 98" stroke={INK} strokeWidth="5" fill="none" />
    <path d="M50 60C52 72 49 82 44 98" stroke={paint(p, "gold")} strokeWidth={p.fine ? 2.3 : 3} fill="none" />
    <path d="M51 74l4.5-1.5l-4.2 4zM48 85l-4.6-1.6l3.7 4.6z" fill={GOLD} />
    <Leaf p={p} root={[50, 78]} tip={[83, 71]} width={7.5} bend={-3} />
    <Leaf p={p} root={[48.5, 83]} tip={[15, 73]} width={7.5} bend={3} />
    {WHORLS.map(([r, count, turn, spread, cy], ring) =>
      Array.from({ length: count }, (_, i) => {
        const deg = turn + (360 * i) / count;
        const { shape, lip } = petal(50, cy, r, deg, spread);
        return (
          <g key={`${ring}-${i}`}>
            <path d={shape} fill={`url(#${p.id}w${ring})`} stroke={INK} strokeWidth={(ring > 2 ? 0.8 : 1.1) * p.k} />
            {p.fine && ring < 4 && <path d={sector(50, cy, r * 0.55, r * 0.95, deg, spread * 0.8, 20 - ring * 4)} stroke="#4D381E" strokeWidth=".42" strokeOpacity=".7" />}
            {p.fine && <path d={lip} fill="none" stroke="#FFF1CC" strokeWidth=".5" strokeOpacity=".75" />}
          </g>
        );
      }),
    )}
    <path d="M47.6 34.5C47.5 31.5 52.7 31.2 52.7 34.2C52.7 36.4 49.6 36.4 49.7 34.4" stroke={GOLD_HI} strokeWidth={0.6 * p.k} fill="none" />
  </>
);

const Compass: Scene = ({ p }) => (
  <>
    <circle cx="50" cy="46" r="33" fill="#081A1F" fillOpacity=".7" />
    <DegreeRing p={p} cx={50} cy={46} r={33} />
    <CompassRose p={p} cx={50} cy={46} r={35} />
    <Cloud p={p} transform="translate(8 7)" />
    <Cloud p={p} transform="translate(77 27) scale(-.78 .78)" scale={0.78} />
  </>
);

const Quill: Scene = ({ p }) => {
  const cut = { stroke: INK, strokeWidth: 0.8 * p.k };
  const bottle = "M25 68C19 71 17 76 17.5 82C18 88 23 91 35 91S52 88 52.5 82C53 76 51 71 45 68Z";
  return (
    <>
      <Star p={p} x={28} y={33} r={p.fine ? 5.5 : 6.5} />
      <Cloud p={p} dim transform="translate(6 -4)" />
      <Feather
        p={p}
        unit={1.05}
        spec={{ foot: [34, 65], bend: [45, 39], tip: [80, 13], width: [13, 14], from: 0.22, splits: [[0.2, 0.44, 0.66], [0.14, 0.32, 0.53, 0.72]], barbs: 34 }}
      />
      {/* inkwell */}
      <path d={bottle} fill={paint(p, "deep")} {...cut} />
      <Hatched p={p} name="qb" shape={bottle} lines={hatch(16, 66, 38, 26, 1.3, 0, 6)} width={0.4} opacity={0.6} />
      <path d="M21.5 80C21.5 75.5 23.5 73 26.5 71.5" stroke="#FFF1CC" strokeWidth={1.3 * p.k} fill="none" />
      <path d="M27 62H43V69H27Z" fill={paint(p, "gold")} {...cut} />
      <ellipse cx="35" cy="62" rx="9.5" ry="2.8" fill={paint(p, "pale")} {...cut} />
      <ellipse cx="35" cy="62" rx="6" ry="1.5" fill={INK} />
      <path d="M34 63.2L36.3 57.5" stroke={paint(p, "pale")} strokeWidth="2.1" />
      {/* a flourish of ink */}
      <path d="M54 88C62 80 70 80 70 85.5C70 90 62 90 63 84.5C64 78 76 76 84 72" stroke={paint(p, "edge")} strokeWidth={1.15 * p.k} fill="none" />
      {p.fine && <path d="M58 91.5C66 92.5 74 87 82 79" stroke={GOLD_LO} strokeWidth=".7" fill="none" />}
    </>
  );
};

export const SCENES: Record<AvatarKind, Scene> = {
  moon: Moon,
  swallow: Swallow,
  envelope: Envelope,
  lantern: Lantern,
  raven: Raven,
  key: Key,
  candle: Candle,
  rose: Rose,
  compass: Compass,
  quill: Quill,
};

/** Where the light behind each motif sits. */
export const GLOW: Record<AvatarKind, Pt> = {
  moon: [58, 42],
  swallow: [52, 44],
  envelope: [50, 46],
  lantern: [49, 47],
  raven: [48, 42],
  key: [50, 48],
  candle: [47, 25],
  rose: [50, 36],
  compass: [50, 46],
  quill: [56, 40],
};
