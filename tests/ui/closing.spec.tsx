// Channels that NetEase ends: 小米 has ended (2 March 2026), 果盘 ends on 24 February 2027.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { card, choose, inScenario, names } from "./window";

/** Only the clock on the wall stands still: the timers of the page go on. */
const at = (day: string) => vi.setSystemTime(new Date(day));
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  at("2026-12-25T12:00:00+08:00");
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const moveButton = (name: string) => screen.getByRole("button", { name: new RegExp(`^转官服「${name}」`) });
const openChooser = async (user: Parameters<Parameters<typeof inScenario>[1]>[0]) => {
  await user.click(screen.getByRole("button", { name: "直接登录" }));
  await user.click(await screen.findByRole("menuitem", { name: "登录渠道服…" }));
  return screen.findByRole("dialog", { name: "选择渠道" });
};

describe("a channel that has ended", () => {
  it("keeps the card, which explains instead of signing in", async () => {
    await inScenario("closing", async (user, m) => {
      const signIn = vi.spyOn(m.api, "signIn").mockResolvedValue(undefined as never);
      const page = vi.spyOn(m.api, "openClosingPage");
      expect(names()).toEqual(["晚枫", "传灯", "夜雨"]);
      expect(moveButton("传灯").getAttribute("aria-label")).toBe("转官服「传灯」，小米 · 安卓 · 已停运");
      await user.click(moveButton("传灯"));
      const sheet = await screen.findByRole("dialog", { name: "小米渠道服已停运" });
      expect(signIn).not.toHaveBeenCalled();
      expect(sheet.textContent).toContain("网易已在 2026 年 3 月 2 日停止第五人格的小米渠道服");
      expect(sheet.textContent).toContain("找回游戏资产");
      await user.click(within(sheet).getByRole("button", { name: "官方说明" }));
      expect(page).toHaveBeenCalledWith("xiaomi");
      // The end may have been put off: there is still a way in.
      await user.click(within(sheet).getByRole("button", { name: "仍要登录" }));
      await waitFor(() => expect(signIn).toHaveBeenCalledWith({ mode: "channel", profile_id: "p-chuandeng", channel: "xiaomi" }));
      await waitFor(() => expect(sheet.isConnected).toBe(false));
    });
  });

  it("cannot be chosen for a new account; a search says why", async () => {
    await inScenario("closing", async (user) => {
      const chooser = await openChooser(user);
      expect(within(chooser).queryByRole("button", { name: /小米/ })).toBeNull();
      await user.type(within(chooser).getByRole("searchbox"), "xm");
      expect(within(chooser).getByText("小米渠道服已停运")).toBeTruthy();
      await user.click(within(chooser).getByRole("button", { name: "怎么转到官服" }));
      const sheet = await screen.findByRole("dialog", { name: "小米渠道服已停运" });
      // Nobody asked for an account's login here.
      expect(within(sheet).queryByRole("button", { name: "仍要登录" })).toBeNull();
    });
  });

  it("the account can be turned into one of the official server", async () => {
    await inScenario("closing", async (user, m) => {
      const update = vi.spyOn(m.api, "updateProfile");
      await choose(user, "传灯", "编辑账号");
      const form = await screen.findByRole("dialog", { name: "编辑账号" });
      expect(form.textContent).toContain("2026 年 3 月 2 日已停运，不能再登录。");
      await user.click(within(form).getByRole("radio", { name: "官服" }));
      expect(form.textContent).not.toContain("已停运");
      await user.click(within(form).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(update).toHaveBeenCalledWith("p-chuandeng", expect.objectContaining({ mode: "official", channel: null })));
      await waitFor(() => expect(card("传灯").getAttribute("aria-label")).toBe("登录「传灯」，网易官服 · 安卓"));
    });
  });
});

describe("a channel that is about to end", () => {
  it("signs in as before and says when it ends", async () => {
    await inScenario("closing", async (user, m) => {
      const signIn = vi.spyOn(m.api, "signIn").mockResolvedValue(undefined as never);
      expect(card("夜雨").getAttribute("aria-label")).toBe("登录「夜雨」，果盘 · 即将停运");
      await user.click(card("夜雨"));
      expect(signIn).toHaveBeenCalledWith({ mode: "channel", profile_id: "p-yeyu", channel: "guopan" });

      await choose(user, "夜雨", "转到官服");
      const sheet = await screen.findByRole("dialog", { name: "果盘渠道服即将停运" });
      expect(sheet.textContent).toContain("网易将在 2027 年 2 月 24 日停止");
      expect(sheet.textContent).toContain("公告写的是「233乐园（果盘）渠道」");
      await user.click(within(sheet).getByRole("button", { name: "关闭" }));
      await waitFor(() => expect(sheet.isConnected).toBe(false));

      const chooser = await openChooser(user);
      expect(within(within(chooser).getByRole("list", { name: "全部渠道" })).getByRole("button", { name: /^果盘\s*2027 年 2 月 24 日停运$/ })).toBeTruthy();
    });
  });

  it("says so in the form of a new account", async () => {
    await inScenario("closing", async (user) => {
      await user.click(screen.getByRole("button", { name: "添加账号" }));
      const form = await screen.findByRole("dialog", { name: "添加账号" });
      await user.click(within(form).getByRole("radio", { name: "渠道服" }));
      await user.click(within(form).getByRole("button", { name: /选择渠道/ }));
      const chooser = await screen.findByRole("dialog", { name: "选择渠道" });
      await user.click(within(within(chooser).getByRole("list", { name: "常用渠道" })).getByRole("button", { name: /果盘/ }));
      expect(form.textContent).toContain("2027 年 2 月 24 日停运，请尽快转到官服。");
    });
  });

  it("is over by itself at three in the afternoon of that day", async () => {
    at("2027-02-24T14:59:59+08:00");
    await inScenario("closing", async () => {
      expect(card("夜雨")).toBeTruthy();
    });
    cleanup();
    at("2027-02-24T15:00:00+08:00");
    await inScenario("closing", async (user) => {
      expect(moveButton("夜雨").getAttribute("aria-label")).toContain("果盘 · 已停运");
      const chooser = await openChooser(user);
      expect(within(chooser).queryByRole("button", { name: /果盘/ })).toBeNull();
    });
  });
});
