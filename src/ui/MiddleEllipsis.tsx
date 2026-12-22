// Ellipsize long names in the middle ("雾都夜行人…回声") so both ends stay recognisable.
import { useLayoutEffect, useRef, useState } from "react";

let canvas: HTMLCanvasElement | null = null;

export function middleTruncate(text: string, fits: (s: string) => boolean): string {
  if (fits(text)) return text;
  const chars = [...text];
  let lo = 1;
  let hi = chars.length - 1;
  let best = chars[0] + "…";
  while (lo <= hi) {
    const k = (lo + hi) >> 1;
    const head = Math.ceil(k / 2);
    const tail = k - head;
    // A dot or space next to the ellipsis would read as part of it.
    const start = chars.slice(0, head).join("").replace(/[\s·・.]+$/, "");
    const end = tail > 0 ? chars.slice(chars.length - tail).join("").replace(/^[\s·・.]+/, "") : "";
    const s = start + "…" + end;
    if (fits(s)) {
      best = s;
      lo = k + 1;
    } else hi = k - 1;
  }
  return best;
}

export function MiddleEllipsis({ text, className }: { text: string; className?: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [shown, setShown] = useState(text);

  useLayoutEffect(() => {
    setShown(text);
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const fit = () => {
      const w = el.clientWidth;
      if (!w) return;
      canvas ??= document.createElement("canvas");
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      const cs = getComputedStyle(el);
      ctx.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
      const ls = parseFloat(cs.letterSpacing) || 0;
      setShown(middleTruncate(text, (s) => ctx.measureText(s).width + ls * [...s].length <= w + 0.5));
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    document.fonts?.ready.then(fit).catch(() => {});
    return () => ro.disconnect();
  }, [text]);

  if (shown === text) {
    return (
      <span ref={ref} className={`mid-ellipsis ${className ?? ""}`}>
        {text}
      </span>
    );
  }
  return (
    <span ref={ref} className={`mid-ellipsis ${className ?? ""}`} title={text}>
      <span className="sr-only">{text}</span>
      <span aria-hidden="true">{shown}</span>
    </span>
  );
}
