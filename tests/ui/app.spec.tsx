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

/** Renders the window in one of the mock backend's scenarios. */
async function inScenario(name: string, run: (user: ReturnType<typeof userEvent.setup>, m: Awaited<ReturnType<typeof load>>) => Promise<void>) {
  window.history.replaceState(null, "", `?scenario=${name}`);
  try {
    const m = await load();
    render(<m.App store={new m.Store()} />);
    await screen.findByRole("tablist", { name: "服务器" });
    await run(userEvent.setup(), m);
  } finally {
    window.history.replaceState(null, "", "/");
  }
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

  it("manages accounts from the account list while a login is waiting", async () => {
    await inScenario("waiting", async (user) => {
      const selector = await screen.findByRole("button", { name: /当前：晚枫/ });
      expect(screen.queryByRole("button", { name: "管理账号" })).toBeNull();
      await user.click(selector);
      const picker = await screen.findByRole("dialog", { name: "切换账号" });
      await user.click(within(picker).getByRole("button", { name: "管理账号" }));
      const manage = await screen.findByRole("dialog", { name: "管理账号" });
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "切换账号" })).toBeNull());
      await user.click(within(manage).getByRole("button", { name: "关闭" }));
      expect(document.activeElement).toBe(selector);
    });
  });

  it("keeps the keyboard in the account list when a row goes away or reaches the end", async () => {
    await inScenario("multi", async (user) => {
      await user.click(await screen.findByRole("button", { name: "管理账号" }));
      const manage = await screen.findByRole("dialog", { name: "管理账号" });
      within(manage).getByRole("button", { name: "移除「雾岛」" }).focus();
      await user.keyboard("{Enter}");
      await waitFor(() => expect(within(manage).queryByRole("button", { name: "移除「雾岛」" })).toBeNull());
      await waitFor(() => expect(document.activeElement).toBe(within(manage).getByRole("button", { name: "移除「来信」" })));
      within(manage).getByRole("button", { name: "上移「来信」" }).focus();
      await user.keyboard("{Enter}");
      await waitFor(() => expect(document.activeElement).toBe(within(manage).getByRole("button", { name: "下移「来信」" })));
      // Nothing behind the layer can take the focus.
      screen.getByRole("button", { name: "继续登录" }).focus();
      expect(document.activeElement).toBe(manage);
    });
  });

  it("takes the player to the first field that needs attention", async () => {
    await inScenario("multi", async (user) => {
      await user.click(await screen.findByRole("button", { name: "添加账号" }));
      const dialog = await screen.findByRole("dialog", { name: "添加账号" });
      await user.type(within(dialog).getByLabelText("备注名"), "新号");
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await within(dialog).findByText(/请选择角色所在平台/);
      await waitFor(() => expect(document.activeElement).toBe(within(dialog).getByRole("radio", { name: "安卓" })));
      await user.click(within(dialog).getByRole("radio", { name: "渠道服" }));
      expect(within(dialog).queryByText(/请选择角色所在平台/)).toBeNull();
    });
  });

  it("tells about a newer version and installs it on request only", async () => {
    await inScenario("multi&update=available", async (user, m) => {
      const start = vi.spyOn(m.api, "startUpdate");
      const shown: unknown[] = [];
      Element.prototype.scrollIntoView = function () {
        shown.push(this.getAttribute("data-section"));
      };
      await user.click(await screen.findByRole("button", { name: "新版本 0.2.0" }));
      const sheet = await screen.findByRole("dialog", { name: "设置" });
      await within(sheet).findByText(/修复减少动画/);
      within(sheet).getByText(/^1\.\d MB，只下载改动的部分$/);
      expect(shown.filter(Boolean)).toContain("update");
      expect(start).not.toHaveBeenCalled();
      await user.click(within(sheet).getByRole("button", { name: "下载并安装" }));
      const bar = await within(sheet).findByRole("progressbar", { name: "下载进度" });
      await waitFor(() => expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(5));
      await user.click(within(sheet).getByRole("button", { name: "取消" }));
      await within(sheet).findByRole("button", { name: "下载并安装" });
    });
  });

  it("says so when the whole installer has to be fetched after all", async () => {
    const section = async (scenario: string, run: (sheet: HTMLElement) => void) =>
      inScenario(`multi&update=${scenario}`, async (user) => {
        await user.click(screen.getByRole("button", { name: "设置" }));
        run(await screen.findByRole("dialog", { name: "设置" }));
        cleanup();
      });
    await section("full", (sheet) => {
      within(sheet).getByText(/^1\d\.\d MB$/);
      expect(within(sheet).queryByText(/补丁/)).toBeNull();
    });
    await section("instead", (sheet) => within(sheet).getByText("补丁没有用上，改为下载完整安装包。"));
  });

  it("reports whether the window works, so that a broken new version can be undone", async () => {
    const m = await load();
    const ready = vi.spyOn(m.api, "uiReady");
    render(<m.App store={new m.Store()} />);
    await waitFor(() => expect(ready).toHaveBeenCalledWith(true));
    cleanup();

    const broken = await load();
    const told = vi.spyOn(broken.api, "uiReady");
    vi.spyOn(broken.api, "bootstrap").mockRejectedValue({ code: "x", message: "坏了" });
    render(<broken.App store={new broken.Store()} />);
    await screen.findByRole("alert");
    await waitFor(() => expect(told).toHaveBeenCalledWith(false));
    expect(told).toHaveBeenCalledTimes(1);
  });

  it("looks for updates when asked and can be told not to", async () => {
    await inScenario("multi", async (user, m) => {
      const patch = vi.spyOn(m.api, "updateSettings");
      expect(screen.queryByRole("button", { name: /新版本/ })).toBeNull();
      await user.click(screen.getByRole("button", { name: "设置" }));
      const sheet = await screen.findByRole("dialog", { name: "设置" });
      await user.click(within(sheet).getByRole("button", { name: "检查更新" }));
      await within(sheet).findByText("正在检查…");
      await within(sheet).findByText(/已经是最新版本/);
      await user.click(within(sheet).getByRole("switch", { name: /自动检查更新/ }));
      expect(patch).toHaveBeenCalledWith({ update_check: false });
    });
  });

  it("asks before a backup replaces the data, and works on read-only data", async () => {
    await inScenario("multi&health=newer", async (user, m) => {
      const restore = vi.spyOn(m.api, "restoreBackup");
      await screen.findByText(/现在只能查看/);
      await user.click(screen.getByRole("button", { name: "设置" }));
      const sheet = await screen.findByRole("dialog", { name: "设置" });
      const first = async () => (await within(sheet).findAllByRole("button", { name: "恢复" }))[0];
      await user.click(await first());
      await within(sheet).findByText(/会换掉现在的账号档案和设置/);
      await user.click(within(sheet).getByRole("button", { name: "取消" }));
      expect(within(sheet).queryByRole("button", { name: "确认恢复" })).toBeNull();
      expect(restore).not.toHaveBeenCalled();
      await user.click(await first());
      await user.click(within(sheet).getByRole("button", { name: "确认恢复" }));
      await waitFor(() => expect(restore).toHaveBeenCalledTimes(1));
      await waitFor(() => expect(screen.queryByText(/现在只能查看/)).toBeNull());
    });
  });

  it("a cancelled login can be dismissed and leaves the account actions in place", async () => {
    await inScenario("cancelled", async (user, m) => {
      const cancel = vi.spyOn(m.api, "cancelLogin");
      await screen.findByText("已取消登录。");
      expect(screen.getByRole("button", { name: "添加账号" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "管理账号" })).toBeTruthy();
      await user.click(screen.getByRole("button", { name: "知道了" }));
      await waitFor(() => expect(screen.queryByText("已取消登录。")).toBeNull());
      expect(cancel).toHaveBeenCalledTimes(1);
      await screen.findByRole("button", { name: "继续登录" });
    });
  });

  it.each(["not-installed", "install-invalid"])("links to the official site at home and in the settings (%s)", async (scenario) => {
    await inScenario(scenario, async (user, m) => {
      const site = vi.spyOn(m.api, "openOfficialSite");
      await user.click(await screen.findByRole("button", { name: "去官网下载" }));
      expect(site).toHaveBeenCalledTimes(1);
      await user.click(screen.getByRole("button", { name: "游戏位置详情" }));
      const settings = await screen.findByRole("dialog", { name: "设置" });
      await user.click(within(settings).getByRole("button", { name: "去官网下载" }));
      expect(site).toHaveBeenCalledTimes(2);
    });
  });

  it("does not offer the download once the game was found", async () => {
    const user = userEvent.setup();
    const m = await load();
    await renderApp(m);
    await user.click(screen.getByRole("button", { name: "游戏位置详情" }));
    await screen.findByRole("dialog", { name: "设置" });
    expect(screen.queryByRole("button", { name: "去官网下载" })).toBeNull();
  });

  it("accepts the folder of a game that is running", async () => {
    await inScenario("game-running", async (user, m) => {
      const choose = vi.spyOn(m.api, "chooseGameDir");
      await user.click(await screen.findByRole("button", { name: "设置" }));
      const settings = await screen.findByRole("dialog", { name: "设置" });
      await user.click(within(settings).getByRole("button", { name: "选择位置" }));
      await screen.findByText("已设置游戏位置。");
      expect((await choose.mock.results[0].value).status).toBe("running");
    });
  });

  it("changes between the dark and the light theme in the settings", async () => {
    const user = userEvent.setup();
    const m = await load();
    const update = vi.spyOn(m.api, "updateSettings");
    await renderApp(m);
    const theme = () => document.documentElement.dataset.theme;
    expect(theme()).toBe("dark");
    await user.click(screen.getByRole("button", { name: "设置" }));
    const group = within(await screen.findByRole("dialog", { name: "设置" })).getByRole("radiogroup", { name: "界面颜色" });
    await user.click(within(group).getByRole("radio", { name: "浅色" }));
    expect(update).toHaveBeenLastCalledWith({ theme: "light" });
    await waitFor(() => expect(theme()).toBe("light"));
    expect(within(group).getByRole("radio", { name: "浅色" }).getAttribute("aria-checked")).toBe("true");
    await user.click(within(group).getByRole("radio", { name: "深色" }));
    await waitFor(() => expect(theme()).toBe("dark"));
  });

  it("changes the theme with one click in the title bar", async () => {
    const user = userEvent.setup();
    const m = await load();
    const update = vi.spyOn(m.api, "updateSettings");
    await renderApp(m);
    await user.click(screen.getByRole("button", { name: "切换到浅色" }));
    expect(update).toHaveBeenLastCalledWith({ theme: "light" });
    await user.click(await screen.findByRole("button", { name: "切换到深色" }));
    expect(update).toHaveBeenLastCalledWith({ theme: "dark" });
    await screen.findByRole("button", { name: "切换到浅色" });
    expect(document.documentElement.dataset.theme).toBe("dark");
  });

  it("follows the theme of Windows until the button is used", async () => {
    let dark = false;
    const heard = new Set<() => void>();
    vi.stubGlobal("matchMedia", (query: string) => ({
      get matches() {
        return query.includes("color-scheme") && dark;
      },
      addEventListener: (_: string, f: () => void) => heard.add(f),
      removeEventListener: (_: string, f: () => void) => heard.delete(f),
    }));
    try {
      await inScenario("multi&theme=system", async (user) => {
        const theme = () => document.documentElement.dataset.theme;
        expect(theme()).toBe("light");
        dark = true;
        act(() => heard.forEach((f) => f()));
        expect(theme()).toBe("dark");
        await user.click(screen.getByRole("button", { name: "切换到浅色" }));
        await waitFor(() => expect(theme()).toBe("light"));
        act(() => heard.forEach((f) => f()));
        expect(theme()).toBe("light");
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("exports the accounts and adds those of a file", async () => {
    const user = userEvent.setup();
    const m = await load();
    const cards = vi.spyOn(m.api, "profileCards");
    const write = vi.spyOn(m.api, "exportAccounts");
    await renderApp(m);
    await user.click(screen.getByRole("button", { name: "设置" }));
    const sheet = within(await screen.findByRole("dialog", { name: "设置" }));
    await user.click(sheet.getByRole("button", { name: "导出账号" }));
    expect(write).toHaveBeenCalledWith(expect.stringMatching(/^夜函账号-\d{8}$/));
    await screen.findByText("已导出 4 个账号。");
    cards.mockClear();
    await user.click(sheet.getByRole("button", { name: "导入账号" }));
    await screen.findByText("已导入 2 个账号，4 个已经有了，没有改动。");
    expect(cards).toHaveBeenCalledOnce();
    cards.mockClear();
    await user.click(sheet.getByRole("button", { name: "导入账号" }));
    await screen.findByText("没有导入新账号，6 个已经有了，没有改动。");
    expect(cards).not.toHaveBeenCalled();
    vi.spyOn(m.api, "importAccounts").mockResolvedValue(null);
    await user.click(sheet.getByRole("button", { name: "导入账号" }));
    expect(screen.getAllByText(/^没有导入新账号/)).toHaveLength(1);
  });
});
