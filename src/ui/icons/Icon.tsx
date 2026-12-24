// Original monoline UI icons (24 grid, currentColor). No third-party icon sets.
import type { JSX, SVGProps } from "react";
import { rem } from "../scale";

export type IconName =
  | "gear"
  | "minimize"
  | "close"
  | "chevron-down"
  | "chevron-right"
  | "chevron-up"
  | "to-top"
  | "check"
  | "plus"
  | "arrow"
  | "search"
  | "grip"
  | "edit"
  | "remove"
  | "undo"
  | "folder"
  | "info"
  | "refresh"
  | "alert"
  | "back"
  | "picture"
  | "sun"
  | "moon"
  | "in"
  | "out";

const PATHS: Record<IconName, JSX.Element> = {
  gear: (
    <>
      <path d="M18.28 10.33L20.28 10.58L20.28 13.42L18.28 13.67L17.62 15.26L18.86 16.85L16.85 18.86L15.26 17.62L13.67 18.28L13.42 20.28L10.58 20.28L10.33 18.28L8.74 17.62L7.15 18.86L5.14 16.85L6.38 15.26L5.72 13.67L3.72 13.42L3.72 10.58L5.72 10.33L6.38 8.74L5.14 7.15L7.15 5.14L8.74 6.38L10.33 5.72L10.58 3.72L13.42 3.72L13.67 5.72L15.26 6.38L16.85 5.14L18.86 7.15L17.62 8.74Z" />
      <circle cx="12" cy="12" r="2.6" />
    </>
  ),
  minimize: <path d="M6 12.5h12" />,
  close: <path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />,
  "chevron-down": <path d="M7 10l5 5 5-5" />,
  "chevron-up": <path d="M7 14l5-5 5 5" />,
  "to-top": <path d="M6 5.5h12M12 19V9.5M7.5 13.5L12 9l4.5 4.5" />,
  "chevron-right": <path d="M10 7l5 5-5 5" />,
  check: <path d="M5.5 12.5l4.2 4.2L18.5 7.5" />,
  plus: <path d="M12 5.5v13M5.5 12h13" />,
  // Slim engraved arrow: long shaft, open head.
  arrow: <path d="M3.5 12h16.5M15.8 7.8L20 12l-4.2 4.2" />,
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="5.6" />
      <path d="M14.6 14.6l4.9 4.9" />
    </>
  ),
  grip: (
    <>
      <circle cx="9" cy="7" r=".9" fill="currentColor" stroke="none" />
      <circle cx="15" cy="7" r=".9" fill="currentColor" stroke="none" />
      <circle cx="9" cy="12" r=".9" fill="currentColor" stroke="none" />
      <circle cx="15" cy="12" r=".9" fill="currentColor" stroke="none" />
      <circle cx="9" cy="17" r=".9" fill="currentColor" stroke="none" />
      <circle cx="15" cy="17" r=".9" fill="currentColor" stroke="none" />
    </>
  ),
  edit: <path d="M5 19l1-4.2L15.8 5l3.2 3.2L9.2 18zM13.8 7l3.2 3.2M5 19h14" />,
  remove: <path d="M5.5 7.5h13M10 7.5V5.5h4v2M7.5 7.5l.8 11h7.4l.8-11M10.5 10.5v5M13.5 10.5v5" />,
  undo: <path d="M8.5 6.5L5 10l3.5 3.5M5.5 10h8.2a4.8 4.8 0 010 9.6H10" />,
  folder: <path d="M4 7.5V18h16V9.5h-8.2L10 7.5zM4 7.5V6h5.5" />,
  info: (
    <>
      <circle cx="12" cy="12" r="8" />
      <path d="M12 11v5.5M12 7.8v.4" />
    </>
  ),
  refresh: <path d="M18.5 8.5A7 7 0 1 0 19 13M18.8 4.8v3.9h-3.9" />,
  alert: (
    <>
      <path d="M12 4.5l8 14H4z" />
      <path d="M12 10v4M12 16.2v.3" />
    </>
  ),
  back: <path d="M14 7l-5 5 5 5" />,
  picture: (
    <>
      <path d="M4.5 5.5h15v13h-15z" />
      <path d="M4.5 16l4.4-4.6 3.6 3.6 2.6-2.4 4.4 4" />
      <circle cx="15" cy="9.4" r="1.3" />
    </>
  ),
  sun: (
    <>
      <circle cx="12" cy="12" r="3.7" />
      <path d="M12 4.2v1.9M12 17.9v1.9M4.2 12h1.9M17.9 12h1.9M6.5 6.5l1.3 1.3M16.2 16.2l1.3 1.3M17.5 6.5l-1.3 1.3M7.8 16.2l-1.3 1.3" />
    </>
  ),
  in: <path d="M12 4v10.5M7.8 10.6l4.2 4.200 4.200-4.200M5 16.500V19h14v-2.500" />,
  out: <path d="M12 15V4.500M7.800 8.600L12 4.400l4.200 4.200M5 16.500V19h14v-2.500" />,
  moon: <path d="M19 14.1A7.6 7.6 0 1 1 9.9 5a6.1 6.1 0 0 0 9.1 9.1z" />,
};

export function Icon({ name, size = 20, ...rest }: { name: IconName; size?: number } & SVGProps<SVGSVGElement>) {
  return (
    <svg
      width={rem(size)}
      height={rem(size)}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      {...rest}
    >
      {PATHS[name]}
    </svg>
  );
}
