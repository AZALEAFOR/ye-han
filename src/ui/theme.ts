// Which of the two sets of colours the window has.
import { useEffect, useState } from "react";
import type { ThemePref } from "../bridge/types";

export type Theme = "dark" | "light";

const DARK = "(prefers-color-scheme: dark)";
const systemTheme = (): Theme => (typeof window.matchMedia !== "function" || window.matchMedia(DARK).matches ? "dark" : "light");

/** Fades the whole window from one set of colours to the other. */
export function changeTheme(apply: () => void) {
  const doc = document as Document & { startViewTransition?: (f: () => void) => unknown };
  if (!doc.startViewTransition || document.hidden || !document.documentElement.dataset.theme || document.documentElement.dataset.motion === "reduced") apply();
  else doc.startViewTransition(apply);
}

/** The colours to show; with 「跟随系统」 they change together with those of Windows. */
export function useTheme(pref: ThemePref | undefined): Theme | undefined {
  const [system, setSystem] = useState(systemTheme);
  useEffect(() => {
    if (pref !== "system" || typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia(DARK);
    const follow = () => setSystem(systemTheme());
    follow();
    mq.addEventListener("change", follow);
    return () => mq.removeEventListener("change", follow);
  }, [pref]);
  return pref === "system" ? system : pref;
}
