// Every window above the home page: rises on a spring, follows the pointer when its head is pulled,
// and closes when it is pulled down far or fast enough.
// - Esc closes only the top-most layer.
// - Focus moves in on open, stays inside, and returns to where it was on close.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { dismissPassingToasts } from "../state/toasts";
import { Motion, SHEET } from "./motion";
import { rem } from "./scale";

type Layer = { close: () => void; panel: RefObject<HTMLElement | null> };
const stack: Layer[] = [];
let installed = false;

function installKeys() {
  if (installed || typeof document === "undefined") return;
  installed = true;
  document.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Escape" || e.isComposing) return;
      const top = stack[stack.length - 1];
      if (!top) return;
      e.preventDefault();
      e.stopPropagation();
      top.close();
    },
    true,
  );
  // The focused button may vanish with its row or become disabled; Tab then starts from the
  // page and would walk into the window behind the layer.
  document.addEventListener("focusin", (e) => {
    const panel = stack[stack.length - 1]?.panel.current;
    const el = e.target as Element;
    if (panel && !panel.contains(el) && !el.closest(".toasts")) panel.focus({ preventScroll: true });
  });
}

export function useLayer(active: boolean, close: () => void, panel: RefObject<HTMLElement | null>) {
  const closeRef = useRef(close);
  closeRef.current = close;
  // Off the stack before the focus goes back to what is behind the layer (also a layout effect).
  useLayoutEffect(() => {
    if (!active) return;
    installKeys();
    const layer: Layer = { close: () => closeRef.current(), panel };
    stack.push(layer);
    return () => {
      stack.splice(stack.indexOf(layer), 1);
    };
  }, [active, panel]);
}

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => !el.closest("[inert]") && el.getAttribute("aria-hidden") !== "true" && el.tabIndex >= 0);
}

/** Pulled down by more than this part of its height, it closes. */
const FAR = 0.3;
/** Or let go faster than this (px per second). */
const FAST = 650;

export interface SheetProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** "tall" always fills the height of the window but for a margin; "card" is as high as its content. */
  kind?: "tall" | "card";
  /** Design px (scaled with the window, see scale.ts). */
  width?: number;
  className?: string;
  /** Left and right end of the head. Without `end` there is 「完成」, which closes. */
  start?: ReactNode;
  end?: ReactNode;
  initialFocus?: RefObject<HTMLElement | null>;
  returnFocus?: RefObject<HTMLElement | null>;
  children: ReactNode;
}

export function Sheet({ open, onClose, title, kind = "tall", width = 620, className, start, end, initialFocus, returnFocus, children }: SheetProps) {
  const [mounted, setMounted] = useState(open);
  const panel = useRef<HTMLDivElement>(null);
  const dim = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const motion = useRef<Motion | null>(null);
  const pull = useRef<{ id: number; from: number; y: number; at: number; v: number } | null>(null);
  const letGo = useRef<number | undefined>(undefined);
  const isOpen = useRef(open);
  isOpen.current = open;

  useLayer(open, onClose, panel);

  /** From its place to just below the window. */
  const way = useCallback(() => {
    const box = panel.current?.getBoundingClientRect();
    const down = motion.current?.now().x ?? 0;
    return box && box.height ? window.innerHeight - (box.top - down) + 24 : 800;
  }, []);

  useEffect(() => {
    if (!open) return;
    opener.current = document.activeElement as HTMLElement | null;
    dismissPassingToasts();
    setMounted(true);
  }, [open]);

  useLayoutEffect(() => {
    if (!mounted) return;
    if (open) {
      if (!motion.current) {
        const far = way();
        motion.current = new Motion(
          () => [
            [panel.current, (y) => ({ transform: `translateY(${y.toFixed(2)}px)` })],
            [dim.current, (y) => ({ opacity: String(Math.max(0, Math.min(1, 1 - y / far))) })],
          ],
          far,
          SHEET,
          0.3,
        );
      }
      motion.current.go(0);
      (initialFocus?.current ?? panel.current)?.focus({ preventScroll: true });
      return;
    }
    const back = returnFocus?.current ?? opener.current;
    if (back && document.contains(back)) back.focus({ preventScroll: true });
    const speed = letGo.current;
    letGo.current = undefined;
    const gone = () => {
      motion.current = null;
      setMounted(false);
    };
    if (motion.current) motion.current.go(way(), gone, speed);
    else gone();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, mounted]);

  useEffect(() => () => motion.current?.dispose(), []);

  if (!mounted) return null;

  const release = () => {
    const p = pull.current;
    pull.current = null;
    if (!p) return;
    const height = panel.current?.offsetHeight ?? 600;
    // A pointer that rested before it was lifted has no speed left.
    const v = performance.now() - p.at > 80 ? 0 : p.v;
    if (p.y - p.from > height * FAR || v > FAST) {
      letGo.current = v;
      onClose();
      requestAnimationFrame(() => isOpen.current && motion.current?.go(0));
    } else motion.current?.go(0, undefined, v);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const root = panel.current;
    if (!root || !root.contains(e.target as Node)) return;
    const items = focusables(root);
    if (!items.length) return e.preventDefault();
    const [first, last] = [items[0], items[items.length - 1]];
    const here = document.activeElement;
    if (e.shiftKey && (here === first || here === root)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && here === last) {
      e.preventDefault();
      first.focus();
    }
  };

  return createPortal(
    <div className={`layer layer--${kind}${open ? "" : " is-leaving"}`}>
      <div ref={dim} className="dim" onMouseDown={onClose} aria-hidden="true" />
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className={`sheet ${className ?? ""}`}
        style={{ "--w": rem(width) } as CSSProperties}
        onKeyDown={onKeyDown}
      >
        <header
          className="sheet__head"
          onPointerDown={(e) => {
            if (e.button !== 0 || (e.target as Element).closest("button")) return;
            e.currentTarget.setPointerCapture?.(e.pointerId);
            // Caught on its way: it goes on from where it is.
            const y = motion.current?.now().x ?? 0;
            pull.current = { id: e.pointerId, from: e.clientY - y, y: e.clientY, at: performance.now(), v: 0 };
          }}
          onPointerMove={(e) => {
            const p = pull.current;
            if (!p || p.id !== e.pointerId) return;
            const now = performance.now();
            const step = ((e.clientY - p.y) / Math.max(1, now - p.at)) * 1000;
            Object.assign(p, { v: p.v * 0.4 + step * 0.6, y: e.clientY, at: now });
            const y = e.clientY - p.from;
            motion.current?.set(y > 0 ? y : y * 0.1);
          }}
          onPointerUp={release}
          onPointerCancel={release}
        >
          <div className="sheet__start">{start}</div>
          <h2 className="sheet__title">{title}</h2>
          <div className="sheet__end">
            {end ?? (
              <button type="button" className="btn btn--main btn--sm" onClick={onClose}>
                完成
              </button>
            )}
          </div>
        </header>
        {children}
      </div>
    </div>,
    document.body,
  );
}

/** Move focus among `[data-nav]` items with arrow keys (rows, or a grid with `data-cols`). */
export function arrowNav(e: React.KeyboardEvent, container: HTMLElement | null, onEscapeUp?: () => void) {
  if (!container || e.altKey) return;
  const items = Array.from(container.querySelectorAll<HTMLElement>("[data-nav]"));
  if (!items.length) return;
  const i = items.indexOf(document.activeElement as HTMLElement);
  const cols = Number(items[Math.max(0, i)].dataset.cols ?? 1);
  let n: number;
  switch (e.key) {
    case "ArrowDown":
      n = i < 0 ? 0 : i + cols < items.length ? i + cols : items.length - 1;
      break;
    case "ArrowUp":
      if (i < cols && onEscapeUp) {
        e.preventDefault();
        onEscapeUp();
        return;
      }
      n = Math.max(0, i - cols);
      break;
    case "ArrowRight":
    case "ArrowLeft":
      if (cols < 2) return;
      n = Math.max(0, Math.min(items.length - 1, i + (e.key === "ArrowRight" ? 1 : -1)));
      break;
    case "Home":
      n = 0;
      break;
    case "End":
      n = items.length - 1;
      break;
    default:
      return;
  }
  e.preventDefault();
  items[n].focus();
  items[n].scrollIntoView?.({ block: "nearest" });
}
