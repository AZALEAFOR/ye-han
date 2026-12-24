// The full window against the dev mock backend (api.ts falls back to it when DEV and no Tauri).
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";

export type User = ReturnType<typeof userEvent.setup>;
export type Loaded = Awaited<ReturnType<typeof load>>;

/** Fresh modules, so that every test starts from the same accounts. */
export async function load() {
  vi.resetModules();
  const { api } = await import("../../src/bridge/api");
  const { App } = await import("../../src/App");
  const { Store } = await import("../../src/state/store");
  const show = async () => {
    render(<App store={new Store()} />);
    await screen.findByRole("button", { name: "设置" });
  };
  return { api, App, Store, show };
}

/** The window in one of the mock backend's scenarios. `prepare` runs before it opens. */
export async function inScenario(name: string, run: (user: User, m: Loaded) => Promise<void>, prepare?: (m: Loaded) => unknown) {
  window.history.replaceState(null, "", `?scenario=${name}`);
  try {
    const m = await load();
    await prepare?.(m);
    await m.show();
    await run(userEvent.setup(), m);
  } finally {
    window.history.replaceState(null, "", "/");
  }
}

/** The large button of an account's card, whatever it does now. */
export const card = (name: string) => screen.getByRole("button", { name: new RegExp(`^(登录|重试|返回游戏|返回登录窗口)「${name}」`) });
export const names = () => Array.from(document.querySelectorAll(".wall .card__name")).map((n) => n.textContent);

/** Something from the menu of an account's card. */
export async function choose(user: User, name: string, item: string) {
  await user.click(screen.getByRole("button", { name: `更多「${name}」` }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
}

/** jsdom has no PointerEvent. */
export const pointer = (type: string, clientX: number, clientY: number, buttons = 1) => Object.assign(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, buttons, clientX, clientY }), { pointerId: 1 });
