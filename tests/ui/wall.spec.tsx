// What can be done with an account on the wall: remove and bring back, put in order, own picture.
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { card, choose, inScenario, names, pointer, type User } from "./window";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const openSettings = async (user: User) => {
  await user.click(screen.getByRole("button", { name: "设置" }));
  return screen.findByRole("dialog", { name: "设置" });
};
const closeSheet = async (user: User, sheet: HTMLElement, button: string) => {
  await user.click(within(sheet).getByRole("button", { name: button }));
  await waitFor(() => expect(sheet.isConnected).toBe(false));
};

describe("removing", () => {
  it("takes the card away, leaves the keyboard in its place, and undo puts all back", async () => {
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      screen.getByRole("button", { name: "更多「雾岛」" }).focus();
      await user.keyboard("{Enter}");
      const menu = await screen.findByRole("menu", { name: "「雾岛」" });
      // Opened with the keyboard: the first entry is ready.
      expect(document.activeElement).toBe(within(menu).getByRole("menuitem", { name: "编辑账号" }));
      await user.keyboard("{End}{Enter}");
      await waitFor(() => expect(names()).toEqual(["晚枫", "来信", "长夜"]));
      await waitFor(() => expect(document.activeElement).toBe(card("来信")));
      await user.click(await screen.findByRole("button", { name: "撤销" }));
      await waitFor(() => expect(names()).toEqual(["晚枫", "雾岛", "来信", "长夜"]));
      await waitFor(() => expect(reorder).toHaveBeenLastCalledWith(["p-wanfeng", "p-wudao", "p-laixin", "p-changye"]));
    });
  });

  it("lists removed accounts in the settings, only when there are any, and brings them back", async () => {
    await inScenario("multi", async (user, m) => {
      const restore = vi.spyOn(m.api, "restoreProfile");
      let sheet = await openSettings(user);
      expect(within(sheet).queryByRole("list", { name: "最近移除" })).toBeNull();
      await closeSheet(user, sheet, "完成");
      await choose(user, "雾岛", "移除账号");
      await waitFor(() => expect(names()).not.toContain("雾岛"));
      await choose(user, "来信", "移除账号");
      await waitFor(() => expect(names()).toEqual(["晚枫", "长夜"]));

      sheet = await openSettings(user);
      const list = await within(sheet).findByRole("list", { name: "最近移除" });
      expect(within(list).getAllByRole("listitem")).toHaveLength(2);
      await user.click(within(list).getByRole("button", { name: "恢复「雾岛」" }));
      expect(restore).toHaveBeenCalledWith("p-wudao");
      await waitFor(() => expect(within(list).queryByText("雾岛")).toBeNull());
      expect(names()).toContain("雾岛");
      // The keyboard goes on with the account that is left.
      const last = within(list).getByRole("button", { name: "恢复「来信」" });
      await waitFor(() => expect(document.activeElement).toBe(last));
      await user.keyboard("{Enter}");
      // The section goes away with its last entry.
      await waitFor(() => expect(within(sheet).queryByRole("list", { name: "最近移除" })).toBeNull());
      expect(names()).toHaveLength(4);
      await waitFor(() => expect(sheet.contains(document.activeElement)).toBe(true));
    });
  });

  it("changes nothing on read-only data", async () => {
    await inScenario("multi&health=newer", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      await user.click(screen.getByRole("button", { name: "更多「雾岛」" }));
      const menu = await screen.findByRole("menu");
      for (const name of ["编辑账号", "更换背景", "移到最前", "移除账号"]) expect(within(menu).getByRole("menuitem", { name })).toHaveProperty("disabled", true);
      await user.keyboard("{Escape}");
      card("雾岛").focus();
      await user.keyboard("{Alt>}{ArrowLeft}{/Alt}");
      expect(names()[0]).toBe("晚枫");
      expect(reorder).not.toHaveBeenCalled();
    });
  });
});

describe("putting in order", () => {
  it("moves an account to the front from its menu", async () => {
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      await choose(user, "来信", "移到最前");
      expect(reorder).toHaveBeenCalledTimes(1);
      expect(reorder).toHaveBeenCalledWith(["p-laixin", "p-wanfeng", "p-wudao", "p-changye"]);
      expect(names()).toEqual(["来信", "晚枫", "雾岛", "长夜"]);
      expect(screen.getByText("「来信」移到第 1 位")).toBeTruthy();
      await user.click(screen.getByRole("button", { name: "更多「来信」" }));
      expect(await screen.findByRole("menuitem", { name: "移到最前" })).toHaveProperty("disabled", true);
    });
  });

  it("goes from card to card with the arrow keys and moves them together with Alt", async () => {
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      card("晚枫").focus();
      await user.keyboard("{ArrowRight}{ArrowRight}");
      expect(document.activeElement).toBe(card("来信"));
      await user.keyboard("{Alt>}{ArrowLeft}{/Alt}");
      expect(reorder).toHaveBeenLastCalledWith(["p-wanfeng", "p-laixin", "p-wudao", "p-changye"]);
      expect(names()).toEqual(["晚枫", "来信", "雾岛", "长夜"]);
      expect(document.activeElement).toBe(card("来信"));
    });
  });

  it("changes places among the accounts on screen; those of the other server keep theirs", async () => {
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      await user.click(screen.getByRole("radio", { name: "渠道服" }));
      await choose(user, "长夜", "移到最前");
      expect(names()).toEqual(["长夜", "来信"]);
      expect(reorder).toHaveBeenLastCalledWith(["p-wanfeng", "p-wudao", "p-changye", "p-laixin"]);
    });
  });

  it("puts everything back when the order could not be saved", async () => {
    await inScenario("multi", async (user, m) => {
      vi.spyOn(m.api, "reorderProfiles").mockRejectedValue({ code: "x", message: "没有保存成功。" });
      await choose(user, "来信", "移到最前");
      await screen.findByText("没有保存成功。");
      expect(names()).toEqual(["晚枫", "雾岛", "来信", "长夜"]);
    });
  });

  it("does not play the entrance of a card again when it only changes its place", async () => {
    // jsdom has no animations. The browser starts these anew for every element that is moved.
    class Entrance {
      finish = vi.fn();
      constructor(
        readonly target: Element,
        readonly iterations = 1,
      ) {}
      get effect() {
        return { target: this.target, getTiming: () => ({ iterations: this.iterations }) };
      }
    }
    vi.stubGlobal("CSSAnimation", Entrance);
    const cell = (name: string) => card(name).closest("li")!;
    let running: Entrance[] = [];
    Object.assign(Element.prototype, { getAnimations: () => running });
    try {
      await inScenario("multi", async (user) => {
        const [moved, other, turning] = [new Entrance(cell("长夜")), new Entrance(card("晚枫")), new Entrance(card("雾岛"), Infinity)];
        running = [moved, other, turning];
        await choose(user, "长夜", "移到最前");
        await waitFor(() => expect(names()[0]).toBe("长夜"));
        expect(moved.finish).toHaveBeenCalled();
        expect(other.finish).toHaveBeenCalled();
        expect(turning.finish).not.toHaveBeenCalled();

        // A card that was not there before does fade in.
        running = [];
        const show = (name: string) => user.click(within(screen.getByRole("radiogroup", { name: "服务器" })).getByRole("radio", { name }));
        await show("官服");
        await waitFor(() => expect(names()).toEqual(["晚枫", "雾岛"]));
        const made: Entrance[] = [];
        Object.assign(Element.prototype, {
          getAnimations: () => {
            if (!made.length) made.push(new Entrance(cell("长夜")), new Entrance(cell("晚枫")));
            return made;
          },
        });
        await show("全部");
        await waitFor(() => expect(made).toHaveLength(2));
        expect(made[0].finish).not.toHaveBeenCalled();
        expect(made[1].finish).toHaveBeenCalled();
      });
    } finally {
      delete (Element.prototype as Partial<Element>).getAnimations;
    }
  });

  it("can be dragged: a short pull is a click, a long one makes room and is saved once", async () => {
    // jsdom has no layout: three cells of 300 × 190 in a row.
    const place = (el: Element) => {
      const i = Array.from(el.parentElement!.children).indexOf(el);
      return { left: (i % 3) * 320, top: Math.floor(i / 3) * 210, width: 300, height: 190 };
    };
    const inWall = (el: Element) => el.matches(".wall > li");
    const spies = (["left", "top", "width", "height"] as const).map((k) =>
      vi.spyOn(HTMLElement.prototype, `offset${k[0].toUpperCase()}${k.slice(1)}` as "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
        return inWall(this) ? place(this)[k] : 0;
      }),
    );
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const r = inWall(this) ? place(this) : { left: 0, top: 0, width: 0, height: 0 };
      return { ...r, x: r.left, y: r.top, right: r.left + r.width, bottom: r.top + r.height } as DOMRect;
    });
    expect(spies).toHaveLength(4);
    await inScenario("multi", async (user, m) => {
      const reorder = vi.spyOn(m.api, "reorderProfiles");
      const signIn = vi.spyOn(m.api, "signIn").mockResolvedValue(undefined as never);
      const cell = card("晚枫").closest("li")!;
      fireEvent(card("晚枫"), pointer("pointerdown", 100, 100));
      fireEvent(cell, pointer("pointermove", 103, 101));
      expect(cell.classList.contains("is-held")).toBe(false);
      // Its middle is not yet over the next card.
      fireEvent(cell, pointer("pointermove", 200, 100));
      expect(cell.classList.contains("is-held")).toBe(true);
      expect(names()[0]).toBe("晚枫");
      fireEvent(cell, pointer("pointermove", 400, 100));
      expect(names()).toEqual(["雾岛", "晚枫", "来信", "长夜"]);
      // Still over its new place: nothing flips back.
      fireEvent(cell, pointer("pointermove", 405, 100));
      expect(names()[0]).toBe("雾岛");
      expect(reorder).not.toHaveBeenCalled();
      fireEvent(cell, pointer("pointerup", 405, 100, 0));
      fireEvent.click(card("晚枫"));
      expect(reorder).toHaveBeenCalledTimes(1);
      expect(reorder).toHaveBeenCalledWith(["p-wudao", "p-wanfeng", "p-laixin", "p-changye"]);
      expect(signIn).not.toHaveBeenCalled();
      expect(cell.classList.contains("is-held")).toBe(false);
      await new Promise((r) => setTimeout(r));

      // Interrupted by Windows: as if nothing had happened.
      fireEvent(cell, pointer("pointerdown", 420, 100));
      fireEvent(cell, pointer("pointermove", 100, 100));
      // (The page scrolls meanwhile, as near an edge; the step still counts once.)
      expect(names()[0]).toBe("晚枫");
      fireEvent(cell, pointer("pointercancel", 100, 100, 0));
      expect(names()[0]).toBe("雾岛");
      expect(reorder).toHaveBeenCalledTimes(1);
      await new Promise((r) => setTimeout(r));
      await user.click(card("晚枫"));
      expect(signIn).toHaveBeenCalledTimes(1);
    });
  });
});

describe("own background", () => {
  const picture = (n: number) => `data:image/webp;base64,UklGRiQAAABXRUJQAAA${n}`;
  const shown = (name: string) => card(name).querySelector<HTMLImageElement>(".card__photo");
  const file = (name: string) => fireEvent.change(screen.getByTestId("card-file"), { target: { files: [new File(["x"], name)] } });
  /** Pictures of this size come out of every file and every saved background. */
  function pictures(width: number, height: number) {
    vi.stubGlobal("createImageBitmap", async () => ({ width, height, close: () => {} }));
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ clearRect: () => {}, drawImage: () => {} } as never);
    HTMLImageElement.prototype.decode ??= async () => {};
    return vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(picture(1));
  }
  const editor = () => screen.findByRole("dialog", { name: "卡片背景" });

  it("is chosen, changed and taken away on the card", async () => {
    const pack = pictures(1600, 1000);
    await inScenario("multi", async (user, m) => {
      const save = vi.spyOn(m.api, "setProfileCard");
      expect(shown("雾岛")).toBeNull();
      await choose(user, "雾岛", "更换背景");
      file("a.png");
      let dialog = await editor();
      // The name is in front of the picture, to see how both go together.
      expect(within(dialog).getByText("雾岛")).toBeTruthy();
      expect(within(dialog).queryByRole("button", { name: "移除背景" })).toBeNull();
      await user.click(within(dialog).getByRole("button", { name: "使用" }));
      expect(save).toHaveBeenLastCalledWith("p-wudao", picture(1));
      await waitFor(() => expect(shown("雾岛")?.getAttribute("src")).toBe(picture(1)));
      expect(document.querySelectorAll(".wall .card__photo")).toHaveLength(1);
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

      // Looked at and left alone: nothing to pack again.
      await choose(user, "雾岛", "更换背景");
      await user.click(within(await editor()).getByRole("button", { name: "使用" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(save).toHaveBeenCalledTimes(1);

      await choose(user, "雾岛", "更换背景");
      dialog = await editor();
      pack.mockReturnValue(picture(2));
      await user.click(within(dialog).getByRole("button", { name: "更换图片" }));
      file("b.png");
      await waitFor(async () => {
        await user.click(within(dialog).getByRole("button", { name: "使用" }));
        expect(save).toHaveBeenLastCalledWith("p-wudao", picture(2));
      });
      await waitFor(() => expect(shown("雾岛")?.getAttribute("src")).toBe(picture(2)));
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

      // Comes back with a removed account.
      await choose(user, "雾岛", "移除账号");
      await waitFor(() => expect(names()).not.toContain("雾岛"));
      const sheet = await openSettings(user);
      await user.click(await within(sheet).findByRole("button", { name: "恢复「雾岛」" }));
      await waitFor(() => expect(shown("雾岛")?.getAttribute("src")).toBe(picture(2)));
      await closeSheet(user, sheet, "完成");

      await choose(user, "雾岛", "更换背景");
      await user.click(within(await editor()).getByRole("button", { name: "移除背景" }));
      expect(save).toHaveBeenLastCalledWith("p-wudao", null);
      await waitFor(() => expect(shown("雾岛")).toBeNull());
    });
  });

  it("is there from the first moment, each account with its own", async () => {
    await inScenario(
      "multi",
      async () => {
        expect(shown("晚枫")?.getAttribute("src")).toBe(picture(1));
        expect(shown("雾岛")?.getAttribute("src")).toBe(picture(2));
        expect(shown("来信")).toBeNull();
      },
      async (m) => {
        await m.api.setProfileCard("p-wanfeng", picture(1));
        await m.api.setProfileCard("p-wudao", picture(2));
      },
    );
  });

  it("a wide strip from 0.1.5 shows its middle; another part can be chosen without changing it", async () => {
    pictures(1356, 384);
    await inScenario(
      "multi",
      async (user, m) => {
        const [save, place] = [vi.spyOn(m.api, "setProfileCard"), vi.spyOn(m.api, "setCardPosition")];
        expect(shown("晚枫")?.style.objectPosition).toBe("50% 50%");
        await choose(user, "晚枫", "更换背景");
        const dialog = await editor();
        expect(within(dialog).queryByRole("slider")).toBeNull();
        const view = within(dialog).getByRole("img");
        for (let i = 0; i < 40; i++) fireEvent.keyDown(view, { key: "ArrowRight" });
        await user.click(within(dialog).getByRole("button", { name: "使用" }));
        expect(place).toHaveBeenCalledTimes(1);
        expect(place).toHaveBeenCalledWith("p-wanfeng", 100);
        expect(save).not.toHaveBeenCalled();
        await waitFor(() => expect(shown("晚枫")?.style.objectPosition).toBe("100% 50%"));
        expect(shown("晚枫")?.getAttribute("src")).toBe(picture(1));
      },
      (m) => m.api.setProfileCard("p-wanfeng", picture(1)),
    );
  });

  it("can be chosen in the account form and is saved with it, not before", async () => {
    pictures(1600, 1000);
    await inScenario("multi", async (user, m) => {
      const save = vi.spyOn(m.api, "setProfileCard");
      await choose(user, "雾岛", "编辑账号");
      const form = await screen.findByRole("dialog", { name: "编辑账号" });
      await user.click(within(form).getByRole("radio", { name: "背景图片" }));
      await user.click(within(form).getByRole("button", { name: "上传图片" }));
      fireEvent.change(within(form).getByTestId("card-file"), { target: { files: [new File(["x"], "a.png")] } });
      const dialog = await editor();
      await user.click(within(dialog).getByRole("button", { name: "使用" }));
      await waitFor(() => expect(form.querySelector(".look__card .card__photo")?.getAttribute("src")).toBe(picture(1)));
      expect(save).not.toHaveBeenCalled();
      expect(within(form).getByRole("button", { name: "调整或更换" }).getAttribute("aria-pressed")).toBe("true");
      // A drawn one can be tried without losing the picture.
      await user.click(within(form).getByRole("radio", { name: "玫瑰" }));
      expect(form.querySelector(".look__card .card__photo")).toBeNull();
      await user.click(within(form).getByRole("button", { name: "用上传的图片" }));
      expect(form.querySelector(".look__card .card__photo")?.getAttribute("src")).toBe(picture(1));
      await user.click(within(form).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(save).toHaveBeenCalledWith("p-wudao", picture(1)));
      await waitFor(() => expect(shown("雾岛")?.getAttribute("src")).toBe(picture(1)));

      // Back to a drawn one.
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      await choose(user, "雾岛", "编辑账号");
      const again = await screen.findByRole("dialog", { name: "编辑账号" });
      await user.click(within(again).getByRole("radio", { name: "背景图片" }));
      await user.click(within(again).getByRole("radio", { name: "玫瑰" }));
      await user.click(within(again).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(save).toHaveBeenLastCalledWith("p-wudao", null));
      await waitFor(() => expect(shown("雾岛")).toBeNull());
    });
  });
});
