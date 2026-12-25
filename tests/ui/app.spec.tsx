// Signing in from the wall, the login bar, the settings and the updates.
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { usePassing } from "../../src/ui/Home";
import { card, choose, inScenario, load, names, type User } from "./window";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const bar = () => within(document.querySelector<HTMLElement>(".now")!);
const barShown = () => !!document.querySelector(".now.is-on");
async function openSettings(user: User) {
  await user.click(screen.getByRole("button", { name: "设置" }));
  return screen.findByRole("dialog", { name: "设置" });
}

describe("signing in", () => {
  it("one click on a card signs that account in and says so on the card and in the bar", async () => {
    await inScenario("multi", async (user, m) => {
      const signIn = vi.spyOn(m.api, "signIn");
      expect(barShown()).toBe(false);
      await user.click(card("雾岛"));
      expect(signIn).toHaveBeenCalledTimes(1);
      expect(signIn).toHaveBeenCalledWith({ mode: "official", profile_id: "p-wudao", channel: null });
      await screen.findByRole("button", { name: "取消登录「雾岛」" });
      expect(barShown()).toBe(true);
      expect(bar().getByText("雾岛")).toBeTruthy();
      // The others stay as they are.
      expect(card("晚枫").getAttribute("aria-label")).toBe("登录「晚枫」，网易官服 · 安卓");
    });
  });

  it("a card ignores further clicks while its request is pending; the others do not", async () => {
    await inScenario("multi", async (user, m) => {
      const release: (() => void)[] = [];
      const signIn = vi.spyOn(m.api, "signIn").mockImplementation(() => new Promise((resolve) => void release.push(() => resolve(undefined as never))));
      await user.click(card("晚枫"));
      expect(card("晚枫").getAttribute("aria-label")).toContain("正在打开");
      await user.click(card("晚枫"));
      await user.click(card("晚枫"));
      expect(signIn).toHaveBeenCalledTimes(1);
      await user.click(card("来信"));
      expect(signIn).toHaveBeenCalledTimes(2);
      expect(signIn).toHaveBeenLastCalledWith({ mode: "channel", profile_id: "p-laixin", channel: "bilibili" });
      await act(async () => release.forEach((f) => f()));
      expect(card("晚枫").getAttribute("aria-label")).toBe("登录「晚枫」，网易官服 · 安卓");
    });
  });

  it("two logins go on next to each other, and each card stops its own", async () => {
    await inScenario("multi", async (user, m) => {
      const cancel = vi.spyOn(m.api, "cancelLogin");
      await user.click(card("晚枫"));
      const first = await screen.findByRole("button", { name: "取消登录「晚枫」" });
      await user.click(card("雾岛"));
      await screen.findByRole("button", { name: "取消登录「雾岛」" });
      const id = (await m.api.snapshot()).logins.find((l) => l.profile_id === "p-wanfeng")!.request_id;
      await user.click(first);
      expect(cancel).toHaveBeenCalledTimes(1);
      expect(cancel).toHaveBeenCalledWith(id);
      await waitFor(() => expect(screen.queryByRole("button", { name: "取消登录「晚枫」" })).toBeNull());
      expect(screen.getByRole("button", { name: "取消登录「雾岛」" })).toBeTruthy();
    });
  });

  it("signs in without an account, on either server", async () => {
    await inScenario("multi", async (user, m) => {
      const signIn = vi.spyOn(m.api, "signIn").mockResolvedValue(undefined as never);
      await user.click(screen.getByRole("button", { name: "直接登录" }));
      await user.click(await screen.findByRole("menuitem", { name: "登录官服" }));
      expect(signIn).toHaveBeenLastCalledWith({ mode: "official", profile_id: null, channel: null });
      await user.click(screen.getByRole("button", { name: "直接登录" }));
      await user.click(await screen.findByRole("menuitem", { name: "登录渠道服…" }));
      const chooser = await screen.findByRole("dialog", { name: "选择渠道" });
      expect(signIn).toHaveBeenCalledTimes(1);
      await user.click(within(within(chooser).getByRole("list", { name: "常用渠道" })).getByRole("button", { name: /华为/ }));
      expect(signIn).toHaveBeenLastCalledWith({ mode: "channel", profile_id: null, channel: "huawei" });
    });
  });

  it("lists all running games and brings the chosen one to the front", async () => {
    await inScenario("two-games", async (user, m) => {
      const focus = vi.spyOn(m.api, "focusClient");
      const signIn = vi.spyOn(m.api, "signIn");
      expect(bar().getByText("2 个游戏运行中")).toBeTruthy();
      expect(card("晚枫").getAttribute("aria-label")).toBe("返回游戏「晚枫」，游戏中");
      // A third account can be started next to the two games.
      expect(card("雾岛").getAttribute("aria-label")).toContain("登录「雾岛」");
      await user.click(bar().getByRole("button", { name: "查看" }));
      const dialog = await screen.findByRole("dialog", { name: "运行中的游戏" });
      expect(within(dialog).getByRole("button", { name: /晚枫/ }).textContent).toContain("已运行 1 小时 5 分");
      await user.click(within(dialog).getByRole("button", { name: /来信/ }));
      expect(focus).toHaveBeenCalledWith(18_856);
      expect(signIn).not.toHaveBeenCalled();
    });
  });

  it("a cancelled login can be dismissed and leaves the wall in place", async () => {
    await inScenario("cancelled", async (user, m) => {
      const cancel = vi.spyOn(m.api, "cancelLogin");
      expect(bar().getByText("已取消登录。")).toBeTruthy();
      expect(names()).toHaveLength(4);
      expect(screen.getByRole("button", { name: "添加账号" })).toBeTruthy();
      await user.click(bar().getByRole("button", { name: "知道了" }));
      await waitFor(() => expect(barShown()).toBe(false));
      expect(cancel).toHaveBeenCalledTimes(1);
      expect(card("晚枫").getAttribute("aria-label")).toContain("登录「晚枫」");
    });
  });

  it("「已取消登录。」 goes by itself after a while, and only then", () => {
    vi.useFakeTimers();
    const done = vi.fn();
    const { rerender } = renderHook(({ on }) => usePassing(on, done, 4000), { initialProps: { on: false } });
    vi.advanceTimersByTime(9000);
    expect(done).not.toHaveBeenCalled();
    rerender({ on: true });
    vi.advanceTimersByTime(3900);
    expect(done).not.toHaveBeenCalled();
    vi.advanceTimersByTime(200);
    expect(done).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(9000);
    expect(done).toHaveBeenCalledTimes(1);
  });
});

describe("the wall", () => {
  it("shows the accounts of one server and never signs in or selects by itself", async () => {
    await inScenario("multi", async (user, m) => {
      const [select, signIn] = [vi.spyOn(m.api, "select"), vi.spyOn(m.api, "signIn")];
      expect(names()).toEqual(["晚枫", "雾岛", "来信", "长夜"]);
      await user.click(screen.getByRole("radio", { name: "渠道服" }));
      expect(names()).toEqual(["来信", "长夜"]);
      await user.keyboard("{ArrowLeft}");
      expect(names()).toEqual(["晚枫", "雾岛"]);
      await user.keyboard("{ArrowLeft}");
      expect(names()).toHaveLength(4);
      expect(select).not.toHaveBeenCalled();
      expect(signIn).not.toHaveBeenCalled();
    });
  });

  it("offers a search field once there are many accounts", async () => {
    await inScenario("multi", async () => expect(screen.queryByRole("searchbox")).toBeNull());
    cleanup();
    await inScenario("many", async (user, m) => {
      const signIn = vi.spyOn(m.api, "signIn").mockResolvedValue(undefined as never);
      const search = screen.getByRole("searchbox", { name: "搜索账号" });
      await user.type(search, "哔哩");
      expect(names()).toEqual(["来信"]);
      // Enter goes to the first card, a second Enter signs in.
      await user.keyboard("{Enter}");
      expect(document.activeElement).toBe(card("来信"));
      expect(signIn).not.toHaveBeenCalled();
      await user.keyboard("{Enter}");
      expect(signIn).toHaveBeenCalledTimes(1);
      await user.clear(search);
      await user.type(search, "zzz");
      expect(screen.getByText("没有找到「zzz」")).toBeTruthy();
      await user.click(screen.getByRole("button", { name: "清除搜索" }));
      expect(names()).toHaveLength(12);
    });
  });

  it("edits an account while a login is waiting and gives the focus back", async () => {
    await inScenario("waiting", async (user) => {
      await choose(user, "晚枫", "编辑账号");
      const dialog = await screen.findByRole("dialog", { name: "编辑账号" });
      expect((within(dialog).getByLabelText("名字") as HTMLInputElement).value).toBe("晚枫");
      // Nothing behind the layer can take the focus.
      act(() => card("雾岛").focus());
      expect(document.activeElement).toBe(dialog);
      await user.click(within(dialog).getByRole("button", { name: "取消" }));
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "更多「晚枫」" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(screen.getByRole("button", { name: "取消登录「晚枫」" })).toBeTruthy();
    });
  });

  it("goes from the first to the last button of a window with Shift+Tab", async () => {
    await inScenario("multi", async (user) => {
      const sheet = await openSettings(user);
      within(sheet).getByRole("button", { name: "完成" }).focus();
      await user.tab({ shift: true });
      expect(document.activeElement).toBe(within(sheet).getByRole("button", { name: "开源许可" }));
      await user.tab();
      expect(document.activeElement).toBe(within(sheet).getByRole("button", { name: "完成" }));
    });
  });

  it("takes the player to the first field that needs attention", async () => {
    await inScenario("multi", async (user) => {
      await user.click(screen.getByRole("button", { name: "添加账号" }));
      const dialog = await screen.findByRole("dialog", { name: "添加账号" });
      await user.click(within(dialog).getByRole("radio", { name: "渠道服" }));
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await within(dialog).findByText(/请填写名字/);
      await waitFor(() => expect(document.activeElement).toBe(within(dialog).getByLabelText("名字")));
      await user.type(within(dialog).getByLabelText("名字"), "新号");
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await within(dialog).findByText(/请选择这个账号所属的渠道/);
      await waitFor(() => expect(document.activeElement?.textContent).toContain("选择渠道"));
      await user.click(within(dialog).getByRole("radio", { name: "官服" }));
      expect(within(dialog).queryByText(/请选择这个账号所属的渠道/)).toBeNull();
    });
  });

  it.each([
    ["全部", "官服", { mode: "official", role_platform: "android" }],
    ["官服", "官服", { mode: "official", role_platform: "android" }],
    ["渠道服", "渠道服", { mode: "channel", role_platform: null }],
  ] as const)("adds an account from the page 「%s」 without asking for more than needed", async (page, server, saved) => {
    await inScenario("multi", async (user, m) => {
      const create = vi.spyOn(m.api, "createProfile");
      await user.click(within(screen.getByRole("radiogroup", { name: "服务器" })).getByRole("radio", { name: page }));
      await user.click(screen.getByRole("button", { name: "添加账号" }));
      const dialog = await screen.findByRole("dialog", { name: "添加账号" });
      const on = (name: string) => within(dialog).getByRole("radio", { name }).getAttribute("aria-checked");
      expect(on(server)).toBe("true");
      expect([on("安卓"), on("iOS")]).toEqual([String(saved.role_platform === "android"), "false"]);
      await user.type(within(dialog).getByLabelText("名字"), "新号");
      if (server === "渠道服") {
        await user.click(within(dialog).getByRole("button", { name: /选择渠道/ }));
        const list = await screen.findByRole("dialog", { name: "选择渠道" });
        await user.click(within(list).getAllByRole("button", { name: /哔哩哔哩/ })[0]);
        await waitFor(() => expect(within(dialog).queryByText("选择渠道")).toBeNull());
      }
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ remark: "新号", channel: server === "渠道服" ? "bilibili" : null, ...saved })));
      await waitFor(() => expect(names()).toContain("新号"));
    });
  });

  it("welcomes a new player and takes in the accounts of the old computer", async () => {
    await inScenario("empty", async (user) => {
      expect(screen.getByText("添加第一个账号")).toBeTruthy();
      expect(screen.queryByRole("radiogroup", { name: "服务器" })).toBeNull();
      await user.click(screen.getByRole("button", { name: "导入账号" }));
      await screen.findByText(/^已导入 \d+ 个账号/);
      await waitFor(() => expect(names().length).toBeGreaterThan(0));
      expect(screen.queryByText("添加第一个账号")).toBeNull();
    });
  });
});

describe("updates", () => {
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
      const progress = await within(sheet).findByRole("progressbar", { name: "下载进度" });
      await waitFor(() => expect(Number(progress.getAttribute("aria-valuenow"))).toBeGreaterThan(5));
      await user.click(within(sheet).getByRole("button", { name: "取消" }));
      await within(sheet).findByRole("button", { name: "下载并安装" });
    });
  });

  it("says so when the whole installer has to be fetched after all", async () => {
    const section = async (scenario: string, run: (sheet: HTMLElement) => void) =>
      inScenario(`multi&update=${scenario}`, async (user) => {
        run(await openSettings(user));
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
    await m.show();
    await waitFor(() => expect(ready).toHaveBeenCalledWith(true));
    cleanup();

    const broken = await load();
    const told = vi.spyOn(broken.api, "uiReady");
    vi.spyOn(broken.api, "bootstrap").mockRejectedValue({ code: "x", message: "坏了" });
    render(<broken.App store={new broken.Store()} />);
    expect((await screen.findByRole("alert")).textContent).toContain("坏了");
    await waitFor(() => expect(told).toHaveBeenCalledWith(false));
    expect(told).toHaveBeenCalledTimes(1);
  });

  it("looks for updates when asked and can be told not to", async () => {
    await inScenario("multi", async (user, m) => {
      const patch = vi.spyOn(m.api, "updateSettings");
      expect(screen.queryByRole("button", { name: /新版本/ })).toBeNull();
      const sheet = await openSettings(user);
      await user.click(within(sheet).getByRole("button", { name: "检查更新" }));
      await within(sheet).findByText("正在检查…");
      await within(sheet).findByText(/已经是最新版本/);
      await user.click(within(sheet).getByRole("switch", { name: /自动检查更新/ }));
      expect(patch).toHaveBeenCalledWith({ update_check: false });
    });
  });
});

describe("settings", () => {
  it("asks before a backup replaces the data, and works on read-only data", async () => {
    await inScenario("multi&health=newer", async (user, m) => {
      const restore = vi.spyOn(m.api, "restoreBackup");
      await screen.findByText(/现在只能查看/);
      expect(screen.getByRole("button", { name: "添加账号" })).toHaveProperty("disabled", true);
      const sheet = await openSettings(user);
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

  it.each(["not-installed", "install-invalid"])("links to the official site at home and in the settings (%s)", async (scenario) => {
    await inScenario(scenario, async (user, m) => {
      const site = vi.spyOn(m.api, "openOfficialSite");
      await user.click(bar().getByRole("button", { name: "去官网下载" }));
      expect(site).toHaveBeenCalledTimes(1);
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("button", { name: "去官网下载" }));
      expect(site).toHaveBeenCalledTimes(2);
    });
  });

  it("does not offer the download once the game was found", async () => {
    await inScenario("multi", async (user) => {
      await openSettings(user);
      expect(screen.queryByRole("button", { name: "去官网下载" })).toBeNull();
    });
  });

  it("accepts the folder of a game that is running", async () => {
    await inScenario("game-running", async (user, m) => {
      const pick = vi.spyOn(m.api, "chooseGameDir");
      const settings = await openSettings(user);
      await user.click(within(settings).getByRole("button", { name: "选择位置" }));
      await screen.findByText("已设置游戏位置。");
      expect((await pick.mock.results[0].value).status).toBe("running");
    });
  });

  it("changes between the dark and the light theme", async () => {
    await inScenario("multi", async (user, m) => {
      const update = vi.spyOn(m.api, "updateSettings");
      const theme = () => document.documentElement.dataset.theme;
      expect(theme()).toBe("dark");
      const group = within(await openSettings(user)).getByRole("radiogroup", { name: "界面颜色" });
      await user.click(within(group).getByRole("radio", { name: "浅色" }));
      expect(update).toHaveBeenLastCalledWith({ theme: "light" });
      await waitFor(() => expect(theme()).toBe("light"));
      expect(within(group).getByRole("radio", { name: "浅色" }).getAttribute("aria-checked")).toBe("true");
      await user.click(within(group).getByRole("radio", { name: "深色" }));
      await waitFor(() => expect(theme()).toBe("dark"));
    });
  });

  it("changes the theme with one click in the title bar", async () => {
    await inScenario("multi", async (user, m) => {
      const update = vi.spyOn(m.api, "updateSettings");
      await user.click(screen.getByRole("button", { name: "切换到浅色" }));
      expect(update).toHaveBeenLastCalledWith({ theme: "light" });
      await user.click(await screen.findByRole("button", { name: "切换到深色" }));
      expect(update).toHaveBeenLastCalledWith({ theme: "dark" });
      await screen.findByRole("button", { name: "切换到浅色" });
      expect(document.documentElement.dataset.theme).toBe("dark");
    });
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
    await inScenario("multi", async (user, m) => {
      const cards = vi.spyOn(m.api, "profileCards");
      const write = vi.spyOn(m.api, "exportAccounts");
      const sheet = within(await openSettings(user));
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
});
