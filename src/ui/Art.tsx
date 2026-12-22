// Full-window backdrop: ink on the left, the painted night on the right. Decorative only.
// WebGL layers the painting (see art/scene.ts); the still image is the fallback for machines
// without usable GPU acceleration and for compact windows that hide the painting.
import { useEffect, useRef, useState } from "react";
import plate from "../assets/art/night-manor.webp";
import map from "../assets/art/night-manor-map.png";
import { createScene, type Scene } from "./art/scene";
import { rootUnit } from "./scale";

const COMPACT = "(max-width: 699px), (max-height: 479px)";

function geometry() {
  // Same anchors as home.css: the action column ends at 350 design units. In the mockup the
  // painting starts 84 units before that edge and has fully emerged about 100 units after it.
  const unit = rootUnit();
  const edge = 350 * unit;
  return { dpr: Math.min(window.devicePixelRatio || 1, 2), artLeft: edge - 84 * unit, meltFrom: edge - 60 * unit, meltTo: edge + 104 * unit, unit };
}

export function Art() {
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [mode, setMode] = useState<"pending" | "live" | "still">("pending");
  const [generation, setGeneration] = useState(0);

  useEffect(() => {
    const el = host.current;
    const cv = canvas.current;
    if (!el || !cv || typeof window.matchMedia !== "function" || typeof ResizeObserver === "undefined") {
      setMode("still");
      return;
    }
    let scene: Scene | null = null;
    let gone = false;
    const compact = window.matchMedia(COMPACT);
    const root = document.documentElement;
    let nativeVisible = true;

    const sync = () => {
      const live = !document.hidden && nativeVisible && document.hasFocus() && !compact.matches && root.dataset.motion !== "reduced";
      scene?.setRunning(live);
    };
    const size = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      if (!w || !h || compact.matches) return;
      scene?.resize(w, h, geometry());
    };
    const onPointer = (e: PointerEvent) => scene?.setPointer((e.clientX / window.innerWidth) * 2 - 1, (e.clientY / window.innerHeight) * 2 - 1);
    const onLeave = () => scene?.setPointer(0, 0);
    const onNative = (e: Event) => {
      nativeVisible = (e as CustomEvent<boolean>).detail;
      sync();
    };

    const software = import.meta.env.DEV && new URLSearchParams(location.search).get("gl") === "software";
    createScene(cv, plate, map, software, () => gone, () => {
      if (gone) return;
      setMode("still");
      window.setTimeout(() => !gone && setGeneration((g) => g + 1), 1500);
    })
      .then((s) => {
        if (gone) {
          s?.dispose();
          return;
        }
        scene = s;
        setMode(s ? "live" : "still");
        size();
        sync();
      })
      .catch(() => !gone && setMode("still"));

    const ro = new ResizeObserver(size);
    ro.observe(el);
    const mo = new MutationObserver(sync);
    mo.observe(root, { attributes: true, attributeFilter: ["data-motion"] });
    const relayout = () => {
      size();
      sync();
    };
    compact.addEventListener("change", relayout);
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    window.addEventListener("yehan:visibility", onNative);
    document.addEventListener("visibilitychange", sync);
    window.addEventListener("pointermove", onPointer, { passive: true });
    document.addEventListener("pointerleave", onLeave);
    return () => {
      gone = true;
      scene?.dispose();
      ro.disconnect();
      mo.disconnect();
      compact.removeEventListener("change", relayout);
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      window.removeEventListener("yehan:visibility", onNative);
      document.removeEventListener("visibilitychange", sync);
      window.removeEventListener("pointermove", onPointer);
      document.removeEventListener("pointerleave", onLeave);
    };
  }, [generation]);

  return (
    <div className={`art art--${mode}`} ref={host} aria-hidden="true">
      <canvas key={generation} ref={canvas} className="art__canvas" />
      {mode === "still" && (
        <div className="art__still">
          <img src={plate} alt="" draggable={false} />
        </div>
      )}
    </div>
  );
}
