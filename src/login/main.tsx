import { createRoot } from "react-dom/client";
import { Login } from "./Login";
import { hostPort, type Port } from "./protocol";
import "../styles/fonts.css";
import "../styles/tokens.css";
import "../styles/base.css";
import "../styles/sheets.css";
import "./login.css";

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
  await Promise.race([document.fonts.load('16px "Yehan Sans"', "登录 V").catch(() => {}), new Promise((r) => setTimeout(r, 1200))]);
  createRoot(document.getElementById("root")!).render(<Login port={p} />);
});
