import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/posters.css";
import "./styles/base.css";
import "./styles/home.css";
import "./styles/sheets.css";

const root = document.getElementById("root")!;

/** The window stays hidden until the first paint, so wait for the fonts: no blank labels, no
 *  reflow. Bounded, in case a font file is damaged. */
function fontsReady(): Promise<unknown> {
  if (!document.fonts?.load) return Promise.resolve();
  return Promise.race([document.fonts.load('16px "Yehan Sans"', "夜函 V").catch(() => {}), new Promise((r) => setTimeout(r, 1200))]);
}

async function start() {
  await fontsReady();
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void start();
