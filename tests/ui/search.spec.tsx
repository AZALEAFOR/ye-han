import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockProviders } from "../../src/dev/mockBackend";
import { ChannelChooser } from "../../src/ui/ChannelChooser";
import { searchChannels } from "../../src/ui/search";

const providers = mockProviders();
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
    expect(names("百度")).toEqual(["百度旧版"]);
    expect(names("Ｑｑ")).toContain("QQ 登录"); // full-width input
  });
  it("returns nothing for an unknown query and everything for an empty one", () => {
    expect(names("zzzz")).toEqual([]);
    expect(names("  ")).toHaveLength(14);
  });
  it("never lists the official server as a channel", () => {
    expect(names("官服")).toEqual([]);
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
    expect(screen.getByText("最近使用")).toBeTruthy();
    expect(screen.getAllByText("全部渠道").length).toBeGreaterThan(0);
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

  it("without history lists all channels directly", () => {
    render(<ChannelChooser open onClose={() => {}} providers={providers} recent={[]} current={null} onChoose={() => {}} onDetails={() => {}} variant="dialog" />);
    expect(screen.queryByText("最近使用")).toBeNull();
    expect(screen.getByRole("button", { name: "果盘" })).toBeTruthy();
  });
});
