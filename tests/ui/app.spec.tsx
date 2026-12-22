// Full window against the dev mock backend (api.ts falls back to it when DEV and no Tauri).
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// Fresh modules per test so every test starts from the same mock scenario.
async function load() {
  vi.resetModules();
  const { api } = await import("../../src/bridge/api");
  const { App } = await import("../../src/App");
  const { Store } = await import("../../src/state/store");
  return { api, App, Store };
}

async function renderApp(m: Awaited<ReturnType<typeof load>>) {
  const store = new m.Store();
  render(<m.App store={store} />);
  await screen.findByRole("button", { name: /当前：晚枫/ });
  return store;
}

describe("home window", () => {
  it("selecting a profile calls api.select and never begins a login", async () => {
    const user = userEvent.setup();
    const m = await load();
    const select = vi.spyOn(m.api, "select");
    const begin = vi.spyOn(m.api, "beginLogin");
    const perform = vi.spyOn(m.api, "perform");
    await renderApp(m);

    await user.click(screen.getByRole("button", { name: /当前：晚枫/ }));
    const dialog = await screen.findByRole("dialog", { name: "切换账号" });
    await user.click(within(dialog).getByRole("button", { name: /雾岛/ }));

    await waitFor(() => expect(select).toHaveBeenCalledWith({ mode: "official", profile_id: "p-wudao", channel: null }));
    await screen.findByRole("button", { name: /当前：雾岛/ });
    expect(begin).not.toHaveBeenCalled();
    expect(perform).not.toHaveBeenCalled();
  });

  it("the primary button ignores a second click while the request is pending", async () => {
    const user = userEvent.setup();
    let release: () => void = () => {};
    const m = await load();
    const begin = vi.spyOn(m.api, "beginLogin").mockImplementation(
      () =>
        new Promise((resolve) => {
          release = () => resolve(undefined as never);
        }),
    );
    await renderApp(m);
    const primary = screen.getByRole("button", { name: "继续登录" });
    await user.click(primary);
    await screen.findByRole("button", { name: "正在打开…" });
    await user.click(screen.getByRole("button", { name: "正在打开…" }));
    await user.click(screen.getByRole("button", { name: "正在打开…" }));
    expect(begin).toHaveBeenCalledTimes(1);
    await act(async () => release());
  });

  it("switching tabs restores each tab's own selection", async () => {
    const user = userEvent.setup();
    const m = await load();
    const select = vi.spyOn(m.api, "select");
    await renderApp(m);
    await user.click(screen.getByRole("tab", { name: "渠道服" }));
    await waitFor(() => expect(select).toHaveBeenLastCalledWith({ mode: "channel", profile_id: "p-laixin", channel: "bilibili" }));
    await screen.findByRole("button", { name: /当前：来信/ });
    // Arrow key goes back to 官服 and restores 晚枫.
    screen.getByRole("tab", { name: "渠道服" }).focus();
    await user.keyboard("{ArrowLeft}");
    await waitFor(() => expect(select).toHaveBeenLastCalledWith({ mode: "official", profile_id: "p-wanfeng", channel: null }));
  });

  it("lists all running games and brings the chosen one to the front", async () => {
    window.history.replaceState(null, "", "?scenario=two-games");
    try {
      const user = userEvent.setup();
      const m = await load();
      const focus = vi.spyOn(m.api, "focusClient");
      const begin = vi.spyOn(m.api, "beginLogin");
      render(<m.App store={new m.Store()} />);
      // A third account can be started next to the two games.
      await screen.findByRole("button", { name: /当前：雾岛/ });
      expect(screen.getByRole("button", { name: "继续登录" })).toBeTruthy();
      expect(screen.getByText("2 个游戏运行中")).toBeTruthy();
      await user.click(screen.getByRole("button", { name: "运行中的游戏" }));
      const dialog = await screen.findByRole("dialog", { name: "运行中的游戏" });
      expect(within(dialog).getByRole("button", { name: /晚枫/ }).textContent).toContain("已运行 1 小时 5 分");
      await user.click(within(dialog).getByRole("button", { name: /来信/ }));
      expect(focus).toHaveBeenCalledWith(18_856);
      expect(begin).not.toHaveBeenCalled();
    } finally {
      window.history.replaceState(null, "", "/");
    }
  });
});
