// The graphics driver prepares blurred glass, soft shadows and moving layers the first time they are
// drawn, which takes 50 to 150 ms: the first menu of the day would stutter. So right after the
// window is there, everything that will move later moves once where nobody sees it. Measured
// 2026-12-24 with fresh starts, see docs/ARCHITECTURE.md §9.
import { motionReduced } from "./motion";

/** As long as the longest of the movements. */
const LASTS_MS = 700;
const WAIT_MS = 350;
/** px */
const BLURS = [1, 1.5, 2, 2.5, 3, 4, 5, 6, 7, 8, 10, 12, 14, 17, 20, 24];

export function rehearse(): () => void {
  let stage: HTMLElement | undefined;
  let end = 0;
  const start = window.setTimeout(() => {
    if (motionReduced() || document.hidden || typeof document.body.animate !== "function") return;
    stage = document.createElement("div");
    stage.className = "rehearsal";
    stage.setAttribute("aria-hidden", "true");
    stage.inert = true;
    // Copies of what is on the page, and look-alikes of what is not there yet. An icon in each:
    // with lines in it a layer is drawn in another way.
    const tabs = document.querySelector(".bar .seg")?.outerHTML ?? "";
    const icon = document.querySelector(".bar .icon svg")?.outerHTML ?? "";
    const item = `<span class="menu__item">${icon}夜函</span>`;
    const row = `<div class="row">${icon}<span class="row__text">夜函</span>${tabs}<button class="btn btn--main btn--sm">夜函</button></div>`;
    stage.innerHTML = `
      <div class="glass menu" style="left:18%;top:18%;--ox:100%;--oy:0px">${item.repeat(6)}</div>
      <div class="glass toast" style="position:absolute;left:30%;top:1rem">${icon}<span class="toast__text">夜函</span><button class="btn btn--sm">夜函</button></div>
      <div class="glass now">${icon}<div class="now__text"><p class="now__name">夜函</p><p class="now__msg">夜函</p></div><button class="btn btn--main">夜函</button></div>
      ${["tall", "card"].map((kind) => `<div class="layer layer--${kind}"><div class="dim"></div><div class="sheet" style="--w:38rem"><div class="sheet__body"><div class="group">${row.repeat(4)}</div></div></div></div>`).join("")}`;
    // A held card, and one with a picture of its own if there is any.
    const cards = [".wall__cell:has(.poster)", ".wall__cell:has(.card__photo)"].map((q) => document.querySelector(q)).filter((c) => !!c);
    for (const card of cards) {
      const box = card.getBoundingClientRect();
      const copy = card.cloneNode(true) as HTMLElement;
      copy.removeAttribute("data-id");
      copy.classList.add("is-held");
      copy.querySelector(".card")?.insertAdjacentHTML("beforeend", `<span class="pill ring"><svg viewBox="0 0 34 34" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M17 3a14 14 0 1 1-12 7" /></svg><i></i></span>`);
      Object.assign(copy.style, { position: "absolute", left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
      stage.append(copy);
      copy.animate([{ transform: "none" }, { transform: "translate(6rem, 3.3rem) scale(1.04)" }], LASTS_MS);
    }
    // The cards themselves, by a twentieth of a pixel, which nobody sees: as when they make room for another.
    for (const cell of Array.from(document.querySelectorAll(".wall__cell")).slice(0, 6)) cell.animate([{ transform: "none" }, { transform: "translate(0.05px, 0.03px)" }, { transform: "none" }], LASTS_MS);
    // What has to be fully there to count: in the empty part of the title bar, in the colour of the
    // page or in none, so that still nobody sees it.
    const empty = document.querySelector(".bar__fill")?.getBoundingClientRect();
    if (empty) {
      const page = getComputedStyle(document.body).backgroundColor;
      // Blur of every strength, because a menu that grows passes through them all.
      const looks: Partial<CSSStyleDeclaration>[] = BLURS.map((blur) => ({ backdropFilter: `blur(${blur}px) saturate(180%)` }));
      // A plain field like the ground of a sheet, and a dim one like what is behind it.
      looks.push({ background: page }, { background: `color-mix(in srgb, ${page} 50%, transparent)` });
      // The content of a sheet, which scrolls inside round corners.
      looks.push({ color: page, borderRadius: "0.75rem", overflow: "hidden" });
      const step = empty.width / looks.length;
      looks.forEach((look, i) => {
        const clear = document.createElement("div");
        clear.className = "rehearsal__clear";
        Object.assign(clear.style, { left: `${empty.left + i * step}px`, top: `${empty.top}px`, width: `${step}px`, height: `${empty.height}px`, ...look });
        if (look.color) {
          clear.innerHTML = `<p style="height:200%;will-change:transform">夜函</p>`;
          clear.firstElementChild!.animate([{ transform: "none" }, { transform: "none", offset: 0.4 }, { transform: "translateY(-3.3px)" }], LASTS_MS);
        }
        stage!.append(clear);
        // At rest, and between two pixels as on a card that is being dragged.
        clear.animate([{ opacity: 0 }, { opacity: 1, offset: 0.3 }, { opacity: 1, transform: "none", offset: 0.5 }, { opacity: 1, transform: "translate(3.7px, 1.3px)" }], LASTS_MS);
      });
    }
    document.body.append(stage);
    for (const sheet of stage.querySelectorAll(".sheet")) sheet.animate([{ transform: "translateY(100%)" }, { transform: "none" }], LASTS_MS);
    requestAnimationFrame(() => stage?.querySelector(".now")?.classList.add("is-on"));
    end = window.setTimeout(() => stage?.remove(), LASTS_MS);
  }, WAIT_MS);
  return () => {
    window.clearTimeout(start);
    window.clearTimeout(end);
    stage?.remove();
  };
}
