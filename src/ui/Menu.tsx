// A small menu that grows out of the point it was asked for.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { Icon, type IconName } from "./icons/Icon";
import { motionReduced } from "./motion";
import { arrowNav, useLayer } from "./Sheet";

export interface MenuItem {
  label: string;
  icon: IconName;
  run: () => void;
  red?: boolean;
  disabled?: boolean;
}
export interface MenuAt {
  /** Window coordinates of the upper corner. */
  x: number;
  y: number;
  /** The corner at `x` is the right one. */
  end?: boolean;
  /** Opened with the keyboard: the first item has the focus. */
  keys?: boolean;
}

const EDGE = 12;
const LEAVE_MS = 160;

export function Menu({ at, label, items, onClose }: { at: MenuAt | null; label: string; items: MenuItem[]; onClose: () => void }) {
  // What is on screen: stays while the menu leaves.
  const [shown, setShown] = useState<{ at: MenuAt; label: string; items: MenuItem[] } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  useLayer(!!at, onClose, box);

  useLayoutEffect(() => {
    if (at) {
      opener.current = document.activeElement as HTMLElement | null;
      setShown({ at, label, items });
      return;
    }
    if (!shown) return;
    if (box.current?.contains(document.activeElement)) opener.current?.focus({ preventScroll: true });
    const t = window.setTimeout(() => setShown(null), motionReduced() ? 0 : LEAVE_MS);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!shown || !el) return;
    const { x, y, end } = shown.at;
    const [w, h] = [el.offsetWidth, el.offsetHeight];
    const left = Math.max(EDGE, Math.min(end ? x - w : x, window.innerWidth - w - EDGE));
    const top = Math.max(EDGE, Math.min(y, window.innerHeight - h - EDGE));
    el.style.left = `${left}px`;
    el.style.top = `${top}px`;
    el.style.setProperty("--ox", `${x - left}px`);
    el.style.setProperty("--oy", `${y - top}px`);
    (shown.at.keys ? el.querySelector<HTMLElement>("[data-nav]:not(:disabled)") : el)?.focus({ preventScroll: true });
  }, [shown]);

  useEffect(() => {
    if (!at) return;
    window.addEventListener("resize", onClose);
    return () => window.removeEventListener("resize", onClose);
  }, [at, onClose]);

  if (!shown) return null;
  return createPortal(
    <>
      {at && (
        <div
          className="veil"
          onPointerDown={onClose}
          onContextMenu={(e) => {
            e.preventDefault();
            onClose();
          }}
        />
      )}
      <div
        ref={box}
        role="menu"
        aria-label={shown.label}
        tabIndex={-1}
        className={`glass menu${at ? "" : " is-leaving"}`}
        style={{ "--ox": "0px", "--oy": "0px" } as CSSProperties}
        onKeyDown={(e) => {
          if (e.key === "Tab") {
            e.preventDefault();
            onClose();
          } else arrowNav(e, box.current);
        }}
      >
        {shown.items.map((i) => (
          <button
            key={i.label}
            type="button"
            role="menuitem"
            data-nav
            className={`menu__item${i.red ? " menu__item--red" : ""}`}
            disabled={i.disabled}
            onClick={() => {
              // The focus is back on the card before a window opened now asks where it was.
              onClose();
              i.run();
            }}
          >
            <Icon name={i.icon} size={18} strokeWidth={1.7} />
            {i.label}
          </button>
        ))}
      </div>
    </>,
    document.body,
  );
}
