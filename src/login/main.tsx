import { createRoot } from "react-dom/client";
import { Login } from "./Login";
import { hostPort, type Port } from "./protocol";
import "../styles/fonts.css";
import "../styles/tokens.css";
import "../styles/base.css";
import "../styles/home.css";
import "../styles/overlays.css";
import "./login.css";
import "../styles/light.css";

// From the address, so that the first picture of the window is already in the right colours.
if (new URLSearchParams(location.search).get("theme") === "light") document.documentElement.dataset.theme = "light";

async function port(): Promise<Port | null> {
  if (import.meta.env.DEV) {
    const { samplePort } = await import("../dev/loginSamples");
    return hostPort() ?? samplePort();
  }
  return hostPort();
}

void port().then(async (p) => {
  if (!p) return;
  // The window appears once the page says it is ready: with its fonts, but never without end.
  const fonts = [500, 600].map((w) => document.fonts.load(`${w} 16px "Yehan Serif"`, "登录"));
  await Promise.race([Promise.allSettled(fonts), new Promise((r) => setTimeout(r, 1200))]);
  createRoot(document.getElementById("root")!).render(<Login port={p} />);
});
