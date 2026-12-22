// 「管理账号」 against the dev mock backend: the folded 「最近移除」 list and 置顶.
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

type User = ReturnType<typeof userEvent.setup>;

// Fresh modules per test so every test starts from the same mock scenario.
async function load() {
  vi.resetModules();
  const { api } = await import("../../src/bridge/api");
  const { App } = await import("../../src/App");
  const { Store } = await import("../../src/state/store");
  return { api, App, Store };
}

/** Renders the window in one of the mock backend's scenarios. */
async function inScenario(name: string, run: (user: User, m: Awaited<ReturnType<typeof load>>) => Promise<void>) {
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

async function openManage(user: User) {
  await user.click(await screen.findByRole("button", { name: "管理账号" }));
  return screen.findByRole("dialog", { name: "管理账号" });
}

const rows = (sheet: HTMLElement) => within(within(sheet).getByRole("list", { name: "账号顺序" })).getAllByRole("listitem");

describe("manage accounts", () => {
  it("keeps the removed accounts folded until asked, and folds them again on reopening", async () => {
    await inScenario("multi", async (user) => {
      let sheet = await openManage(user);
      expect(within(sheet).queryByRole("button", { name: /最近移除/ })).toBeNull();
      await user.click(within(sheet).getByRole("button", { name: "移除「雾岛」" }));

      let toggle = await within(sheet).findByRole("button", { name: "最近移除 1 个" });
      expect(toggle.closest("h3")).toBeTruthy();
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
      expect(within(sheet).queryByRole("button", { name: "恢复" })).toBeNull();

      await user.click(toggle);
      expect(toggle.getAttribute("aria-expanded")).toBe("true");
      const list = document.getElementById(toggle.getAttribute("aria-controls")!)!;
      expect(within(list).getByText("雾岛")).toBeTruthy();
      expect(within(list).getByRole("button", { name: "恢复" })).toBeTruthy();

      await user.click(within(sheet).getByRole("button", { name: "关闭" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "管理账号" })).toBeNull());
      sheet = await openManage(user);
      toggle = await within(sheet).findByRole("button", { name: "最近移除 1 个" });
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
      expect(within(sheet).queryByRole("button", { name: "恢复" })).toBeNull();
    });
  });

  it("moves an account to the top and keeps the keyboard in its row", async () => {
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      const sheet = await openManage(user);
      expect(within(sheet).getByRole("button", { name: "置顶「晚枫」" })).toHaveProperty("disabled", true);
      within(sheet).getByRole("button", { name: "置顶「来信」" }).focus();
      await user.keyboard("{Enter}");

      expect(reorder).toHaveBeenCalledTimes(1);
      expect(reorder).toHaveBeenCalledWith(["p-laixin", "p-wanfeng", "p-wudao", "p-changye"]);
      await waitFor(() => expect(document.activeElement).toBe(within(sheet).getByRole("button", { name: "下移「来信」" })));
      expect(within(rows(sheet)[0]).getByText("来信")).toBeTruthy();
      expect(within(sheet).getByRole("button", { name: "置顶「来信」" })).toHaveProperty("disabled", true);
      expect(within(sheet).getByRole("button", { name: "置顶「晚枫」" })).toHaveProperty("disabled", false);
    });
  });

  it("takes a restored account out of the removed list", async () => {
    await inScenario("multi", async (user, m) => {
      const restore = vi.spyOn(m.api, "restoreProfile");
      const sheet = await openManage(user);
      await user.click(within(sheet).getByRole("button", { name: "移除「雾岛」" }));
      await within(sheet).findByRole("button", { name: "最近移除 1 个" });
      await user.click(within(sheet).getByRole("button", { name: "移除「来信」" }));
      const toggle = await within(sheet).findByRole("button", { name: "最近移除 2 个" });
      await user.click(toggle);

      const list = document.getElementById(toggle.getAttribute("aria-controls")!)!;
      const row = within(list).getByText("雾岛").closest("li")!;
      await user.click(within(row).getByRole("button", { name: "恢复" }));
      expect(restore).toHaveBeenCalledWith("p-wudao");
      await within(sheet).findByRole("button", { name: "最近移除 1 个" });
      expect(within(list).queryByText("雾岛")).toBeNull();
      expect(within(list).getByText("来信")).toBeTruthy();
      await within(sheet).findByRole("button", { name: "移除「雾岛」" });
      // The keyboard goes on with the account that is left.
      const last = within(list).getByRole("button", { name: "恢复" });
      await waitFor(() => expect(document.activeElement).toBe(last));

      // The section goes away with its last entry, and the keyboard to the account.
      await user.keyboard("{Enter}");
      await waitFor(() => expect(within(sheet).queryByRole("button", { name: /最近移除/ })).toBeNull());
      expect(rows(sheet)).toHaveLength(4);
      await waitFor(() => expect(document.activeElement).toBe(within(sheet).getByRole("button", { name: "编辑「来信」" })));
    });
  });

  it("gives an account a background picture, changes it and takes it away", async () => {
    const picture = (n: number) => `data:image/webp;base64,UklGRiQAAABXRUJQAAA${n}`;
    vi.stubGlobal("createImageBitmap", async () => ({ width: 904, height: 512, close: () => {} }));
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ clearRect: () => {}, drawImage: () => {} } as never);
    const pack = vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(picture(1));
    HTMLImageElement.prototype.decode ??= async () => {};
    await inScenario("multi", async (user, m) => {
      const save = vi.spyOn(m.api, "setProfileCard");
      const sheet = await openManage(user);
      const row = () => within(sheet).getByRole("button", { name: "背景图「雾岛」" }).closest("li")!;
      const shown = () => row().querySelector("img")?.getAttribute("src") ?? null;
      const choose = (name: string) => fireEvent.change(within(sheet).queryByTestId("card-file") ?? screen.getByTestId("card-file"), { target: { files: [new File(["x"], name)] } });
      expect(shown()).toBeNull();

      await user.click(within(sheet).getByRole("button", { name: "背景图「雾岛」" }));
      choose("a.png");
      let dialog = await screen.findByRole("dialog", { name: "账号背景" });
      expect(within(dialog).getByText("雾岛")).toBeTruthy();
      expect(within(dialog).queryByRole("button", { name: "移除背景" })).toBeNull();
      await user.click(within(dialog).getByRole("button", { name: "使用" }));
      expect(save).toHaveBeenLastCalledWith("p-wudao", picture(1));
      await waitFor(() => expect(shown()).toBe(picture(1)));
      expect(document.querySelectorAll(".mrow__card")).toHaveLength(1);
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "账号背景" })).toBeNull());

      // Looked at and left alone: nothing to pack again.
      await user.click(within(sheet).getByRole("button", { name: "背景图「雾岛」" }));
      dialog = await screen.findByRole("dialog", { name: "账号背景" });
      await user.click(within(dialog).getByRole("button", { name: "使用" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "账号背景" })).toBeNull());
      expect(save).toHaveBeenCalledTimes(1);

      await user.click(within(sheet).getByRole("button", { name: "背景图「雾岛」" }));
      dialog = await screen.findByRole("dialog", { name: "账号背景" });
      pack.mockReturnValue(picture(2));
      await user.click(within(dialog).getByRole("button", { name: "更换图片" }));
      choose("b.png");
      await waitFor(async () => {
        await user.click(within(dialog).getByRole("button", { name: "使用" }));
        expect(save).toHaveBeenLastCalledWith("p-wudao", picture(2));
      });
      await waitFor(() => expect(shown()).toBe(picture(2)));

      // Comes back with a removed account, also when the sheet was opened without it.
      await user.click(within(sheet).getByRole("button", { name: "移除「雾岛」" }));
      const toggle = await within(sheet).findByRole("button", { name: "最近移除 1 个" });
      await user.click(within(sheet).getByRole("button", { name: "关闭" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "管理账号" })).toBeNull());
      expect(toggle.isConnected).toBe(false);
      const reopened = await openManage(user);
      await user.click(await within(reopened).findByRole("button", { name: "最近移除 1 个" }));
      expect(reopened.querySelector(".mrow__card")).toBeNull();
      await user.click(within(reopened).getByRole("button", { name: "恢复" }));
      await waitFor(() => expect(reopened.querySelector(".mrow__card")?.getAttribute("src")).toBe(picture(2)));

      // Still there after the sheet was closed.
      await user.click(within(reopened).getByRole("button", { name: "关闭" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "管理账号" })).toBeNull());
      const again = await openManage(user);
      await waitFor(() => expect(again.querySelector("img")?.getAttribute("src")).toBe(picture(2)));
      await user.click(within(again).getByRole("button", { name: "背景图「雾岛」" }));
      dialog = await screen.findByRole("dialog", { name: "账号背景" });
      await user.click(within(dialog).getByRole("button", { name: "移除背景" }));
      expect(save).toHaveBeenLastCalledWith("p-wudao", null);
      await waitFor(() => expect(again.querySelector("img")).toBeNull());
    });
  });

  it("shows the background picture of the chosen account on the home page", async () => {
    const picture = (n: number) => `data:image/webp;base64,UklGRiQAAABXRUJQAAA${n}`;
    await inScenario("multi", async (user, m) => {
      const home = () => document.querySelector(".selector")!;
      const shown = () => home().querySelector("img.selector__card")?.getAttribute("src") ?? null;
      expect(home().textContent).toContain("晚枫");
      expect(shown()).toBeNull();
      expect(home().classList.contains("selector--card")).toBe(false);

      // There from the first picture of the window on, like after a restart.
      await m.api.setProfileCard("p-wanfeng", picture(1));
      await m.api.setProfileCard("p-wudao", picture(2));
      cleanup();
      render(<m.App store={new m.Store()} />);
      await screen.findByRole("tablist", { name: "服务器" });
      expect(shown()).toBe(picture(1));

      // Another account brings its own, and one without a picture none.
      const choose = async (name: string) => {
        await user.click(home());
        await user.click(within(await screen.findByRole("dialog", { name: "切换账号" })).getByRole("button", { name: new RegExp(name) }));
        await waitFor(() => expect(home().textContent).toContain(name));
      };
      await choose("长夜");
      expect(shown()).toBeNull();
      await choose("雾岛");
      expect(shown()).toBe(picture(2));

      // Taken away in the sheet, it is gone here too.
      HTMLImageElement.prototype.decode ??= async () => {};
      vi.stubGlobal("createImageBitmap", async () => ({ width: 904, height: 512, close: () => {} }));
      vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ clearRect: () => {}, drawImage: () => {} } as never);
      const sheet = await openManage(user);
      await user.click(within(sheet).getByRole("button", { name: "背景图「雾岛」" }));
      await user.click(within(await screen.findByRole("dialog", { name: "账号背景" })).getByRole("button", { name: "移除背景" }));
      await waitFor(() => expect(shown()).toBeNull());
    });
  });

  it("changes places while dragging only past the middle of the other row", async () => {
    await inScenario("multi", async (user) => {
      const sheet = await openManage(user);
      const names = () => rows(sheet).map((r) => r.querySelector(".mrow__name")!.textContent);
      const [first, second] = rows(sheet);
      expect(names()).toEqual(["晚枫", "雾岛", "来信", "长夜"]);
      second.getBoundingClientRect = () => ({ top: 100, height: 120 }) as DOMRect;
      const over = (el: Element, clientY: number) => fireEvent(el, Object.assign(new MouseEvent("dragover", { bubbles: true, cancelable: true, clientY }), { dataTransfer: {} }));
      fireEvent.dragStart(first, { dataTransfer: { setData: () => {}, effectAllowed: "" } });
      over(second, 130);
      expect(names()[0]).toBe("晚枫");
      over(second, 170);
      expect(names()[0]).toBe("雾岛");
      // Still over the tall row after it moved: nothing flips back.
      over(second, 170);
      expect(names()[0]).toBe("雾岛");
      over(second, 130);
      expect(names()[0]).toBe("晚枫");
    });
  });

  it("goes from the first to the last button with Shift+Tab", async () => {
    await inScenario("multi", async (user) => {
      const sheet = await openManage(user);
      within(sheet).getByRole("button", { name: "关闭" }).focus();
      await user.tab({ shift: true });
      expect(document.activeElement).toBe(within(sheet).getByRole("button", { name: "添加账号" }));
    });
  });
});
