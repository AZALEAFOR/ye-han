import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/home.css";
import "./styles/overlays.css";
import "./styles/light.css";

const root = document.getElementById("root")!;

/** The window stays hidden until the first paint, so wait for the Song cuts: no blank labels, no
 *  reflow. Bounded, in case a font file is damaged. */
function fontsReady(): Promise<unknown> {
  if (!document.fonts?.load) return Promise.resolve();
  const cuts = [500, 600, 700].map((w) => document.fonts.load(`${w} 16px "Yehan Serif"`, "夜函"));
  return Promise.race([Promise.allSettled(cuts), new Promise((r) => setTimeout(r, 1200))]);
}

async function start() {
  if (import.meta.env.DEV && new URLSearchParams(location.search).has("sheet")) {
    const { IconSheet } = await import("./dev/IconSheet");
    createRoot(root).render(<IconSheet />);
    return;
  }
  await fontsReady();
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void start();
