// A grid whose cells glide to their new places when the order or the choice of them changes, and
// that can be put in order by dragging or with Alt and the arrow keys. The layout itself is an
// ordinary CSS grid; a cell that goes away leaves a copy behind that fades.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { Motion, motionReduced, ROW } from "./motion";

interface Cell {
  el: HTMLElement;
  /** Place in the grid. */
  x: number;
  y: number;
  width: number;
  height: number;
  /** Where it still seems to be, seen from there; `glide` takes it from 1 to 0. */
  dx: number;
  dy: number;
  glide: Motion;
}

interface Drag {
  id: string;
  pointer: number;
  startX: number;
  startY: number;
  /** Where the cell was taken hold of. */
  gripX: number;
  gripY: number;
  /** Where the pointer is now. */
  x: number;
  y: number;
  moving: boolean;
}

/** Pointer movement (px) that makes a press a drag. */
const SLOP = 6;
/** This close to the upper or lower edge (px) a held cell scrolls the page. */
const EDGE = 64;

export function Wall({
  ids,
  onOrder,
  fixed,
  label,
  children,
  last,
}: {
  ids: string[];
  /** The new order after a drag, or a step with the keyboard (then with the id that moved). */
  onOrder: (ids: string[], moved: string) => void;
  /** The order cannot be changed. */
  fixed?: boolean;
  label: string;
  children: (id: string) => ReactNode;
  /** Always at the end, for example 「添加账号」. */
  last?: ReactNode;
}) {
  const [order, setOrder] = useState(ids);
  const [held, setHeld] = useState<string | null>(null);
  const grid = useRef<HTMLUListElement>(null);
  const cells = useRef(new Map<string, Cell>());
  const drag = useRef<Drag | null>(null);
  const swallowClick = useRef(false);
  /** The order while a cell is held: ahead of `order` until React has moved the others. */
  const wanted = useRef(order);
  const scrolling = useRef(0);
  /** Keeps the keyboard focus while React moves the element. */
  const refocus = useRef<string | null>(null);
  /** The cell that had the focus last, and the order on the page. */
  const focused = useRef<string | null>(null);
  const drawn = useRef(order);

  const given = ids.join();
  useLayoutEffect(() => {
    if (!drag.current?.moving) setOrder(ids);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [given]);

  const makeCell = (el: HTMLElement): Cell => {
    const cell: Cell = { el, x: el.offsetLeft, y: el.offsetTop, width: el.offsetWidth, height: el.offsetHeight, dx: 0, dy: 0, glide: null as unknown as Motion };
    cell.glide = new Motion(() => [[cell.el, (p) => ({ transform: p ? `translate(${(cell.dx * p).toFixed(2)}px, ${(cell.dy * p).toFixed(2)}px)` : "none" })]], 0, ROW, 0.002);
    return cell;
  };
  /** Start from (dx, dy) away and settle in place. */
  const settle = (c: Cell, dx: number, dy: number) => {
    c.dx = dx;
    c.dy = dy;
    c.glide.set(1);
    c.glide.go(0);
  };
  const seemsToBe = (c: Cell) => {
    const p = c.glide.now().x;
    return [c.x + c.dx * p, c.y + c.dy * p];
  };

  /** A copy of a cell that has just gone shrinks away where it was. */
  const fade = (c: Cell) => {
    if (motionReduced() || typeof c.el.animate !== "function" || !c.width) return;
    const [x, y] = seemsToBe(c);
    const ghost = c.el.cloneNode(true) as HTMLElement;
    ghost.removeAttribute("data-id");
    ghost.setAttribute("aria-hidden", "true");
    ghost.inert = true;
    Object.assign(ghost.style, { position: "absolute", left: `${x}px`, top: `${y}px`, width: `${c.width}px`, height: `${c.height}px`, transform: "none", animation: "none", pointerEvents: "none" });
    grid.current?.append(ghost);
    ghost.animate([{ opacity: 1, scale: 1 }, { opacity: 0, scale: 0.86 }], { duration: 200, easing: "cubic-bezier(.3,0,.7,1)", fill: "forwards" }).onfinish = () => ghost.remove();
  };

  /** React moves an element by taking it out and putting it in again, and the browser then plays
   *  its entrance once more: the card would vanish and fade in under the player's hand. */
  const skipEntrances = (known: Set<Element>) => {
    for (const a of grid.current?.getAnimations?.({ subtree: true }) ?? []) {
      const { target } = a.effect as KeyframeEffect;
      const cell = target?.closest("[data-id]");
      // What turns forever has no end to go to.
      if (a instanceof CSSAnimation && cell && known.has(cell) && a.effect?.getTiming().iterations !== Infinity) a.finish();
    }
  };

  const measure = (animate: boolean) => {
    const seen = new Set<string>();
    const known = new Set<Element>();
    const gone: Cell[] = [];
    for (const el of Array.from(grid.current?.children ?? []) as HTMLElement[]) {
      const id = el.dataset.id;
      if (!id) continue;
      seen.add(id);
      const c = cells.current.get(id);
      if (!c || c.el !== el) {
        c?.glide.dispose();
        cells.current.set(id, makeCell(el));
        continue;
      }
      known.add(el);
      const [x, y] = [el.offsetLeft, el.offsetTop];
      c.width = el.offsetWidth;
      c.height = el.offsetHeight;
      if (x === c.x && y === c.y) continue;
      const [fromX, fromY] = seemsToBe(c);
      c.x = x;
      c.y = y;
      if (drag.current?.moving && drag.current.id === id) continue;
      if (animate) settle(c, fromX - x, fromY - y);
      else c.glide.set(0);
    }
    for (const [id, c] of cells.current)
      if (!seen.has(id)) {
        gone.push(c);
        cells.current.delete(id);
      }
    if (animate) skipEntrances(known);
    // After the measuring: the copies take no room, but each would cost another layout.
    for (const c of gone) {
      if (animate) fade(c);
      c.glide.dispose();
    }
  };
  useLayoutEffect(() => {
    wanted.current = order;
    measure(true);
    const at = focused.current && !order.includes(focused.current) ? drawn.current.indexOf(focused.current) : -1;
    drawn.current = order;
    if (at >= 0 && document.activeElement === document.body) {
      // It went away with the focus: the keyboard goes on with the one that took its place.
      const stops = grid.current?.querySelectorAll<HTMLElement>("[data-nav]") ?? [];
      stops[Math.min(at, stops.length - 1)]?.focus({ preventScroll: true });
    }
    if (!refocus.current) return;
    cells.current.get(refocus.current)?.el.querySelector<HTMLElement>("[data-nav]")?.focus({ preventScroll: true });
    cells.current.get(refocus.current)?.el.scrollIntoView?.({ block: "nearest" });
    refocus.current = null;
  }, [order]);
  // Another width: everything is simply where it belongs.
  useEffect(() => {
    if (typeof ResizeObserver === "undefined" || !grid.current) return;
    const ro = new ResizeObserver(() => measure(false));
    ro.observe(grid.current);
    return () => ro.disconnect();
  }, []);
  useEffect(
    () => () => {
      cells.current.forEach((c) => c.glide.dispose());
      cancelAnimationFrame(scrolling.current);
    },
    [],
  );

  /** Keep the held cell under the pointer, and make room where it is. */
  const follow = () => {
    const d = drag.current;
    const c = d && cells.current.get(d.id);
    const box = grid.current?.getBoundingClientRect();
    if (!d || !c || !box) return;
    const [left, top] = [d.x - box.left - d.gripX, d.y - box.top - d.gripY];
    c.el.style.transform = `translate(${left - c.x}px, ${top - c.y}px) scale(1.04)`;
    // Scrolling and the pointer both come here: the places have to be known before the next change.
    if (wanted.current !== drawn.current) return;
    const [midX, midY] = [left + c.width / 2, top + c.height / 2];
    for (const [id, o] of cells.current) {
      if (id === d.id || midX < o.x || midY < o.y || midX > o.x + o.width || midY > o.y + o.height) continue;
      const next = wanted.current.filter((x) => x !== d.id);
      next.splice(wanted.current.indexOf(id), 0, d.id);
      wanted.current = next;
      setOrder(next);
      break;
    }
  };

  /** Scrolls while a cell is held near an edge, the faster the nearer. */
  const nudge = () => {
    scrolling.current = 0;
    const d = drag.current;
    const page = grid.current?.closest<HTMLElement>(".scrolls");
    if (!d?.moving || !page) return;
    const box = page.getBoundingClientRect();
    const over = Math.min(0, d.y - box.top - EDGE) + Math.max(0, d.y - box.bottom + EDGE);
    if (!over) return;
    const before = page.scrollTop;
    page.scrollTop += Math.max(-1, Math.min(1, over / EDGE)) * 14;
    if (page.scrollTop !== before) follow();
    scrolling.current = requestAnimationFrame(nudge);
  };

  const release = (e: PointerEvent, keep: boolean) => {
    const d = drag.current;
    if (!d || d.pointer !== e.pointerId) return;
    drag.current = null;
    if (!d.moving) return;
    swallowClick.current = true;
    setTimeout(() => (swallowClick.current = false));
    setHeld(null);
    const c = cells.current.get(d.id);
    const box = grid.current?.getBoundingClientRect();
    if (c && box) settle(c, e.clientX - box.left - d.gripX - c.x, e.clientY - box.top - d.gripY - c.y);
    if (!keep) setOrder(ids);
    else if (wanted.current.join() !== given) onOrder(wanted.current, d.id);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>) => {
    const stops = Array.from(grid.current?.querySelectorAll<HTMLElement>("[data-nav]") ?? []);
    const at = stops.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    const rowOf = (el: HTMLElement) => el.closest("li")!.offsetTop;
    const columns = Math.max(1, stops.filter((s) => rowOf(s) === rowOf(stops[0])).length);
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
    if (!step) return;
    e.preventDefault();
    if (!e.altKey) return stops[Math.max(0, Math.min(stops.length - 1, at + step))].focus();
    const id = stops[at].closest("li")!.dataset.id;
    if (fixed || !id) return;
    const next = order.filter((x) => x !== id);
    next.splice(Math.max(0, Math.min(next.length, order.indexOf(id) + step)), 0, id);
    if (next.join() === order.join()) return;
    refocus.current = id;
    setOrder(next);
    onOrder(next, id);
  };

  // One or two cells share the width instead of leaving most of it empty.
  const few = ids.length + (last ? 1 : 0) <= 2;
  return (
    <ul
      ref={grid}
      className={`wall${few ? " wall--few" : ""}`}
      aria-label={label}
      onKeyDown={onKeyDown}
      onFocus={(e) => (focused.current = (e.target as Element).closest("li")?.dataset.id ?? null)}
      onClickCapture={(e) => {
        if (!swallowClick.current) return;
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      {order
        .filter((id) => ids.includes(id))
        .map((id) => (
          <li
            key={id}
            data-id={id}
            className={`wall__cell${held === id ? " is-held" : ""}`}
            onPointerDown={(e) => {
              if (fixed || e.button !== 0 || (e.target as Element).closest("[data-still]")) return;
              const box = e.currentTarget.getBoundingClientRect();
              drag.current = { id, pointer: e.pointerId, startX: e.clientX, startY: e.clientY, gripX: e.clientX - box.left, gripY: e.clientY - box.top, x: e.clientX, y: e.clientY, moving: false };
            }}
            onPointerMove={(e) => {
              const d = drag.current;
              if (!d || d.pointer !== e.pointerId) return;
              // Let go outside the window.
              if (!(e.buttons & 1)) return release(e, true);
              d.x = e.clientX;
              d.y = e.clientY;
              if (!d.moving) {
                if (Math.hypot(d.x - d.startX, d.y - d.startY) < SLOP) return;
                d.moving = true;
                cells.current.get(id)?.glide.set(0);
                e.currentTarget.setPointerCapture?.(e.pointerId);
                setHeld(id);
              }
              follow();
              if (!scrolling.current) nudge();
            }}
            onPointerUp={(e) => release(e, true)}
            onPointerCancel={(e) => release(e, false)}
          >
            {children(id)}
          </li>
        ))}
      {last && <li className="wall__cell">{last}</li>}
    </ul>
  );
}
