// Layered overlays: anchored popovers, centred dialogs and side sheets.
// - Esc closes only the top-most layer (layer by layer).
// - Focus moves in on open, is trapped while open, and returns to the trigger on close.
// - Enter 180 ms / exit 140 ms, ≤6 px movement; instant when motion is reduced.
import { createPortal } from "react-dom";
import { dismissPassingToasts } from "../state/toasts";
import { rootUnit } from "./scale";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";

type Layer = { id: number; close: () => void; panel: RefObject<HTMLElement | null> };
const stack: Layer[] = [];
let nextId = 1;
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
  useEffect(() => {
    if (!active) return;
    installKeys();
    const layer = { id: nextId++, close: () => closeRef.current(), panel };
    stack.push(layer);
    return () => {
      const i = stack.findIndex((l) => l.id === layer.id);
      if (i >= 0) stack.splice(i, 1);
    };
  }, [active, panel]);
}

export function motionReduced(): boolean {
  return typeof document !== "undefined" && document.documentElement.dataset.motion === "reduced";
}

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => !el.closest("[inert]") && el.getAttribute("aria-hidden") !== "true");
}

export interface OverlayProps {
  open: boolean;
  onClose: () => void;
  variant: "popover" | "dialog" | "sheet";
  labelledBy: string;
  anchor?: RefObject<HTMLElement | null>;
  returnFocus?: RefObject<HTMLElement | null>;
  initialFocus?: RefObject<HTMLElement | null>;
  /** Design px (scaled with the window, see scale.ts). */
  width: number;
  height?: number;
  className?: string;
  side?: "right" | "left";
  children: ReactNode;
}

export function Overlay(props: OverlayProps) {
  const { open, onClose, variant, labelledBy, anchor, returnFocus, initialFocus, width, height, className, children } = props;
  const [mounted, setMounted] = useState(open);
  const [leaving, setLeaving] = useState(false);
  const [pos, setPos] = useState<{ style: CSSProperties; anchored: boolean }>({ style: {}, anchored: false });
  const panelRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);

  useLayer(open, onClose, panelRef);

  // Mount / unmount with exit animation; focus returns as soon as closing starts.
  useEffect(() => {
    if (open) {
      opener.current = (document.activeElement as HTMLElement) ?? null;
      setMounted(true);
      setLeaving(false);
      dismissPassingToasts();
      return;
    }
    if (!mounted) return;
    const target = returnFocus?.current ?? opener.current;
    if (target && document.contains(target)) target.focus({ preventScroll: true });
    if (motionReduced()) {
      setMounted(false);
      return;
    }
    setLeaving(true);
    const t = window.setTimeout(() => {
      setMounted(false);
      setLeaving(false);
    }, 140);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // Position (anchored popovers sit right of the trigger with a 12 px gap when there is room).
  useLayoutEffect(() => {
    if (!mounted) return;
    const place = () => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const u = rootUnit();
      const gap = 12 * u;
      const h = Math.min(height ? height * u : vh, vh - 64 * u);
      const w = Math.min(width * u, vw - 2 * gap);
      if (variant === "sheet") {
        setPos({ style: { width: w }, anchored: false });
        return;
      }
      const a = anchor?.current?.getBoundingClientRect();
      if (variant === "popover" && a && a.width > 0 && vw - (a.right + gap) >= w + 16 * u) {
        const top = Math.max(52 * u, Math.min(a.top + a.height / 2 - h / 2, vh - h - gap));
        setPos({ style: { left: a.right + gap, top, width: w, height: height ? h : undefined, maxHeight: vh - 64 * u }, anchored: true });
        return;
      }
      // Centred by the layer's grid; only size here.
      setPos({ style: { width: w, height: variant === "popover" && height ? h : undefined }, anchored: false });
    };
    place();
    let alive = true;
    document.fonts?.ready.then(() => alive && place()).catch(() => {});
    window.addEventListener("resize", place);
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
    ro?.observe(document.documentElement);
    return () => {
      alive = false;
      ro?.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [mounted, variant, width, height, anchor]);

  // Initial focus.
  useEffect(() => {
    if (!open || !mounted) return;
    const panel = panelRef.current;
    if (!panel) return;
    // Without a field to type into, focus rests on the panel itself; Tab then walks its content.
    const target = initialFocus?.current ?? panel;
    target.focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, mounted]);

  if (!mounted) return null;

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const panel = panelRef.current;
    if (!panel || !panel.contains(e.target as Node)) return;
    const items = focusables(panel);
    if (items.length === 0) {
      e.preventDefault();
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === panel)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  };

  const scrimClass = variant === "popover" && pos.anchored ? "scrim scrim--clear" : "scrim";
  return createPortal(
    <div
      className={`layer layer--${variant}${variant !== "sheet" && !pos.anchored ? " is-centered" : ""}${leaving ? " is-leaving" : ""}`}
      data-side={props.side ?? "right"}
    >
      <div className={scrimClass} onMouseDown={onClose} aria-hidden="true" />
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        tabIndex={-1}
        className={`overlay overlay--${variant}${pos.anchored ? " is-anchored" : ""} ${className ?? ""}`}
        style={pos.style}
        onKeyDown={onKeyDown}
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}

/** Move focus among `[data-nav]` items with arrow keys (rows, or a 2-column grid). */
export function arrowNav(e: React.KeyboardEvent, container: HTMLElement | null, onEscapeUp?: () => void) {
  if (!container) return;
  const keys = ["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight", "Home", "End"];
  if (!keys.includes(e.key)) return;
  const items = Array.from(container.querySelectorAll<HTMLElement>("[data-nav]"));
  if (items.length === 0) return;
  const i = items.indexOf(document.activeElement as HTMLElement);
  const cols = (el: HTMLElement | undefined) => Number(el?.dataset.cols ?? 1);
  let n = i;
  const cur = items[i];
  switch (e.key) {
    case "ArrowDown":
      n = i < 0 ? 0 : Math.min(items.length - 1, i + (cols(cur) > 1 && items[i + cols(cur)]?.dataset.cols === cur.dataset.cols ? cols(cur) : 1));
      break;
    case "ArrowUp":
      if (i <= 0) {
        e.preventDefault();
        onEscapeUp?.();
        return;
      }
      n = Math.max(0, i - (cols(cur) > 1 && items[i - cols(cur)]?.dataset.cols === cur.dataset.cols ? cols(cur) : 1));
      break;
    case "ArrowRight":
      if (cols(cur) < 2) return;
      n = Math.min(items.length - 1, i + 1);
      break;
    case "ArrowLeft":
      if (cols(cur) < 2) return;
      n = Math.max(0, i - 1);
      break;
    case "Home":
      n = 0;
      break;
    case "End":
      n = items.length - 1;
      break;
  }
  e.preventDefault();
  items[n]?.focus();
  items[n]?.scrollIntoView?.({ block: "nearest" });
}
