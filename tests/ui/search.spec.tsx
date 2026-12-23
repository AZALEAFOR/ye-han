import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockProviders } from "../../src/dev/mockBackend";
import { ChannelChooser } from "../../src/ui/ChannelChooser";
import { ProfileDialog } from "../../src/ui/ProfileDialog";
import { StepsDialog } from "../../src/ui/StepsDialog";
import { searchChannels } from "../../src/ui/search";

const providers = mockProviders();
const channelCount = 15;
const names = (q: string) => searchChannels(providers, q).map((p) => p.display_name);

afterEach(cleanup);

describe("channel search", () => {
  it("is case-insensitive", () => {
    expect(names("BILI")).toEqual(["哔哩哔哩"]);
    expect(names("oppo")).toContain("OPPO");
    expect(names("ViVo")).toContain("vivo");
  });
  it("matches aliases and pinyin initials", () => {
    expect(names("blbl")).toEqual(["哔哩哔哩"]);
    expect(names("xm")).toEqual(["小米"]);
    expect(names("百度")).toEqual(["百度（旧版）"]);
    for (const q of ["一号", "益玩", "yhwj", "1号玩家"]) expect(names(q)).toEqual(["一号玩家"]);
    expect(names("Ｑｑ")).toContain("应用宝 · QQ"); // full-width input
  });
  it("returns nothing for an unknown query and everything for an empty one", () => {
    expect(names("zzzz")).toEqual([]);
    expect(names("  ")).toHaveLength(channelCount);
  });
  it("never lists the official server as a channel", () => {
    expect(names("官服")).toEqual([]);
  });
});

describe("a channel that can only be scanned", () => {
  it("says so in the account form, together with the three days", () => {
    const form = (channel: "ewan" | "xiaomi") => {
      render(<ProfileDialog state={{ editing: null, defaultMode: "channel", defaultChannel: channel }} onClose={() => {}} onSaved={() => {}} onShowDetails={() => {}} providers={providers} recent={[]} />);
      const text = screen.getByRole("dialog").textContent;
      cleanup();
      return text;
    };
    expect(form("ewan")).toContain("一号玩家只能扫码登录，大约保存三天，到期后要重新扫码。");
    expect(form("xiaomi")).toContain("渠道账号在该渠道自己的登录页里登录");
  });
  it("explains scanning instead of a login page", () => {
    render(<StepsDialog provider={providers.find((p) => p.id === "channel:ewan")!} onClose={() => {}} />);
    const text = screen.getByRole("dialog").textContent;
    expect(text).toContain("用手机上的游戏扫码登录，大约保存三天");
    expect(text).toContain("重新扫一次码");
    expect(text).not.toContain("登录页");
  });
});

describe("channel chooser", () => {
  it("shows a no-result state with 清除搜索 and 返回全部", async () => {
    const user = userEvent.setup();
    const onChoose = vi.fn();
    render(<ChannelChooser open onClose={() => {}} providers={providers} recent={["bilibili", "xiaomi"]} current={null} onChoose={onChoose} onDetails={() => {}} variant="dialog" />);
    const search = screen.getByRole("searchbox", { name: "搜索渠道" });
    await user.type(search, "zzzz");
    expect(screen.getByText(/没有找到「zzzz」/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "返回全部" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "清除搜索" }));
    expect((search as HTMLInputElement).value).toBe("");
    expect(screen.getByRole("list", { name: "常用渠道" })).toBeTruthy();
  });

  it("filters case-insensitively and Enter picks the first match", async () => {
    const user = userEvent.setup();
    const onChoose = vi.fn();
    render(<ChannelChooser open onClose={() => {}} providers={providers} recent={[]} current={null} onChoose={onChoose} onDetails={() => {}} variant="dialog" />);
    await user.type(screen.getByRole("searchbox", { name: "搜索渠道" }), "HUAWEI");
    expect(screen.getByRole("button", { name: /华为$/ })).toBeTruthy();
    await user.keyboard("{Enter}");
    expect(onChoose).toHaveBeenCalledWith("huawei");
  });

  it("shows six tiles, last used first, and turns to the full list and back", async () => {
    const user = userEvent.setup();
    render(<ChannelChooser open onClose={() => {}} providers={providers} recent={["guopan"]} current={null} onChoose={() => {}} onDetails={() => {}} variant="dialog" />);
    const tiles = within(screen.getByRole("list", { name: "常用渠道" })).getAllByRole("button");
    expect(tiles[0].textContent).toContain("果盘");
    expect(tiles.length).toBe(Math.min(6, channelCount));
    await user.click(screen.getByRole("button", { name: "全部渠道" }));
    const all = within(screen.getByRole("list", { name: "全部渠道" }));
    expect(all.getAllByRole("listitem").length).toBe(channelCount);
    await user.click(screen.getByRole("button", { name: "常用渠道" }));
    expect(screen.queryByRole("list", { name: "全部渠道" })).toBeNull();
  });
});
