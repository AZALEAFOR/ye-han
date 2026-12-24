// The ten signs an account can have, as plain shapes in a 100 × 100 box. Small ones stand on the
// account's round picture, large ones on its poster. Drawn for 夜函; no third-party marks.
// `hole` is the colour that shows through (the ground the sign stands on).
import type { JSX } from "react";
import type { AvatarKind } from "../../bridge/types";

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

const hole = { fill: "none", stroke: "var(--hole)", strokeLinecap: "round", strokeLinejoin: "round" } as const;

export const MOTIF: Record<AvatarKind, JSX.Element> = {
  moon: <path d="M58 10A41 41 0 1 0 90 67A35 35 0 0 1 58 10Z" />,
  swallow: <path d="M43 47C50 27 68 13 95 8C82 20 74 33 70 49C82 58 90 72 95 93L72 72L63 92L54 68C38 66 21 71 5 84C12 63 25 51 43 47Z" />,
  envelope: (
    <>
      <path d="M8 26A10 10 0 0 1 18 18H82A10 10 0 0 1 92 26L58 53A13 13 0 0 1 42 53Z" />
      <path d="M8 37V72A10 10 0 0 0 18 82H82A10 10 0 0 0 92 72V37L63 60A21 21 0 0 1 37 60Z" />
    </>
  ),
  lantern: (
    <>
      <path fillRule="evenodd" d="M50 4A15 15 0 1 1 50 34A15 15 0 1 1 50 4ZM50 12A7 7 0 1 0 50 26A7 7 0 1 0 50 12Z" />
      <path d="M36 28H64L76 42H24Z" />
      <path fillRule="evenodd" d="M27 46H73L68 84H32ZM50 52C52 60 60 63 60 71A10 10 0 0 1 40 71C40 66 43 63 45 59L48 63C47 58 48 55 50 52Z" />
      <rect x="28" y="87" width="44" height="9" rx="4.500" />
    </>
  ),
  raven: <path fillRule="evenodd" d="M10 96C4 52 24 14 58 14C70 14 79 20 84 29L99 43C92 48 84 50 76 50C72 66 60 74 62 96ZM64 27A5 5 0 1 0 64 37A5 5 0 1 0 64 27Z" />,
  key: (
    <g transform="rotate(-45 50 50)">
      <path fillRule="evenodd" d="M22 28A22 22 0 1 1 22 72A22 22 0 1 1 22 28ZM22 40A10 10 0 1 0 22 60A10 10 0 1 0 22 40Z" />
      <path d="M40 45H98A3 3 0 0 1 101 48V66H91V55H84V71H74V55H40Z" />
    </g>
  ),
  candle: (
    <>
      <path d="M53 4C56 20 74 27 74 45A24 24 0 0 1 26 45C26 34 33 28 37 20C39 26 42 29 46 30C44 20 46 11 53 4Z" />
      <path d="M36 74H64A6 6 0 0 1 70 80V97H30V80A6 6 0 0 1 36 74Z" />
    </>
  ),
  rose: (
    <>
      <path d="M50 8C62 4 74 9 78 20C90 24 95 36 91 48C95 60 89 72 77 76C71 87 59 91 50 87C41 91 29 87 23 76C11 72 5 60 9 48C5 36 10 24 22 20C26 9 38 4 50 8Z" />
      <g {...hole} strokeWidth="5.500">
        <path d="M50 40A9 9 0 1 1 41 49A18 18 0 0 1 59 31A21 21 0 0 1 76 52" />
        <path d="M27 42A25 25 0 0 0 47 73A25 25 0 0 0 74 62" />
      </g>
    </>
  ),
  compass: (
    <>
      <path fillRule="evenodd" d="M50 5A45 45 0 1 1 50 95A45 45 0 1 1 50 5ZM50 14A36 36 0 1 0 50 86A36 36 0 1 0 50 14Z" />
      <path fillRule="evenodd" d="M74 26L58 58L26 74L42 42ZM50 45A5 5 0 1 0 50 55A5 5 0 1 0 50 45Z" />
    </>
  ),
  quill: (
    <>
      <path d="M92 6C54 6 24 26 21 66L8 92A3 3 0 0 0 13 95L29 74C44 74 55 70 63 62L52 60C62 58 71 52 77 44L65 43C80 36 90 24 92 6Z" />
      <path {...hole} strokeWidth="4" d="M74 24C54 36 38 52 28 70" />
    </>
  ),
};
