// The player's own avatar: arithmetic of the cut-out, and the way from the file to the profile.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AVATAR_CUT, CARD_CUT, clampView, isWide, panView, placeOf, sourceRect, viewAt, ZOOM_MAX, zoomView, type CropView, type Size } from "../../src/ui/crop";
import { card, choose as fromMenu, load, pointer } from "./window";

const IMAGE = "data:image/webp;base64,UklGRiQAAABXRUJQAAAA";

describe("cut-out", () => {
  const wide = { width: 400, height: 200 };
  const middle = { x: 0.5, y: 0.5, zoom: 1 };
  const square = (size: Size, view: CropView) => {
    const { x, y, width, height } = sourceRect(size, view, AVATAR_CUT);
    expect(height).toBe(width);
    return { x, y, side: width };
  };

  it("starts with the largest square in the middle", () => {
    expect(square(wide, middle)).toEqual({ x: 100, y: 0, side: 200 });
    expect(square({ width: 90, height: 300 }, middle)).toEqual({ x: 0, y: 105, side: 90 });
  });

  it("never leaves the picture", () => {
    expect(square(wide, { x: -3, y: 9, zoom: 1 })).toEqual({ x: 0, y: 0, side: 200 });
    expect(square(wide, { x: 9, y: 9, zoom: 2 })).toEqual({ x: 300, y: 100, side: 100 });
    expect(clampView({ x: 0.5, y: 0.5, zoom: 0.1 }, wide, AVATAR_CUT).zoom).toBe(1);
    expect(clampView({ x: 0.5, y: 0.5, zoom: 99 }, wide, AVATAR_CUT).zoom).toBe(ZOOM_MAX);
    // Zooming out near the edge pulls the square back in.
    expect(square(wide, zoomView({ x: 0.95, y: 0.9, zoom: 6 }, 1))).toEqual({ x: 200, y: 0, side: 200 });
  });

  it("follows the pointer by the same distance at every zoom", () => {
    const at = (zoom: number) => {
      const v = { ...middle, zoom };
      return square(wide, panView(v, wide, AVATAR_CUT, 0.25, 0)).x - square(wide, v).x;
    };
    expect(at(1)).toBeCloseTo(-50);
    expect(at(2)).toBeCloseTo(-25);
  });

  it("cuts backgrounds in the proportions of a card", () => {
    expect(sourceRect({ width: 1600, height: 1000 }, middle, CARD_CUT)).toEqual({ x: 0, y: 0, width: 1600, height: 1000 });
    const tall = { width: 800, height: 1000 };
    expect(sourceRect(tall, middle, CARD_CUT)).toEqual({ x: 0, y: 250, width: 800, height: 500 });
    // Up by half of the preview's width; there is nothing to move to at the sides.
    const moved = clampView(panView(middle, tall, CARD_CUT, 0.3, -0.5), tall, CARD_CUT);
    expect(moved.x).toBe(0.5);
    expect(sourceRect(tall, moved, CARD_CUT).y).toBe(500);
  });

  it("knows the part of an old wide background by its place in percent", () => {
    const strip = { width: 1356, height: 384 };
    expect(isWide(strip, CARD_CUT)).toBe(true);
    expect(isWide({ width: 1280, height: 800 }, CARD_CUT)).toBe(false);
    expect(viewAt(strip, CARD_CUT, 50)).toEqual(middle);
    expect(sourceRect(strip, viewAt(strip, CARD_CUT, 0), CARD_CUT).x).toBeCloseTo(0);
    const right = sourceRect(strip, viewAt(strip, CARD_CUT, 100), CARD_CUT);
    expect(right.x + right.width).toBeCloseTo(1356);
    for (const p of [0, 17, 50, 83, 100]) expect(placeOf(strip, viewAt(strip, CARD_CUT, p), CARD_CUT)).toBe(p);
    // Nothing to choose where the picture is no wider than the card.
    expect(placeOf({ width: 1280, height: 800 }, middle, CARD_CUT)).toBe(50);
  });
});

describe("own avatar", () => {
  const draw = vi.fn();
  beforeEach(() => {
    draw.mockClear();
    vi.stubGlobal("createImageBitmap", async (f: File) => {
      if (f.name.startsWith("broken")) throw new Error("not a picture");
      return { width: 400, height: 200, close: () => {} };
    });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ clearRect: () => {}, drawImage: draw } as never);
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(IMAGE);
  });
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function open() {
    const { api, show } = await load();
    await show();
    return { api, user: userEvent.setup() };
  }
  const choose = (dialog: HTMLElement, name: string) => fireEvent.change(within(dialog).getByTestId("avatar-file"), { target: { files: [new File(["x"], name, { type: "image/png" })] } });
  const point = (el: Element, type: string, clientX: number) => fireEvent(el, pointer(type, clientX, 50));
  const shown = (name: string) => card(name).querySelector(".card__face")?.getAttribute("src") ?? null;

  it("is cut out, saved with a new account and shown on its card", async () => {
    const { api, user } = await open();
    const create = vi.spyOn(api, "createProfile");
    await user.click(screen.getByRole("button", { name: "添加账号" }));
    const dialog = await screen.findByRole("dialog", { name: "添加账号" });
    expect(within(dialog).queryByRole("button", { name: "移除头像" })).toBeNull();

    choose(dialog, "me.png");
    const cropper = await screen.findByRole("dialog", { name: "调整头像" });
    // The preview is there before anything is touched.
    await waitFor(() => expect(draw).toHaveBeenCalledTimes(1));
    expect(draw.mock.lastCall?.slice(1)).toEqual([100, 0, 200, 200, 0, 0, 480, 480]);
    fireEvent.keyDown(within(cropper).getByRole("img"), { key: "ArrowRight" });
    await user.click(within(cropper).getByRole("button", { name: "使用" }));
    // The last drawing is the finished one: 256 px, moved to the right by the arrow key.
    const [, x, , side, , , , w, h] = draw.mock.lastCall as number[];
    expect([side, w, h]).toEqual([200, 256, 256]);
    expect(x).toBeCloseTo(108);

    const change = await within(dialog).findByRole("button", { name: "更换头像" });
    expect(document.activeElement).toBe(change);
    // In the preview of the card at once.
    expect(dialog.querySelector(".look .card__face")?.getAttribute("src")).toBe(IMAGE);
    await user.type(within(dialog).getByLabelText("名字"), "新号");
    await user.click(within(dialog).getByRole("radio", { name: "安卓" }));
    await user.click(within(dialog).getByRole("button", { name: "保存" }));
    await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ remark: "新号", avatar_image: IMAGE })));
    await waitFor(() => expect(shown("新号")).toBe(IMAGE));
    // Without a picture of its own a card stays plain.
    expect(shown("晚枫")).toBeNull();
  });

  it("can be added to an account later and taken away again", async () => {
    const { api, user } = await open();
    const update = vi.spyOn(api, "updateProfile");
    const edit = async () => {
      await fromMenu(user, "雾岛", "编辑账号");
      return screen.findByRole("dialog", { name: "编辑账号" });
    };
    const save = async (dialog: HTMLElement, image: string | null) => {
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(update).toHaveBeenLastCalledWith("p-wudao", expect.objectContaining({ avatar_image: image })));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "编辑账号" })).toBeNull());
    };

    let dialog = await edit();
    choose(dialog, "me.png");
    await user.click(within(await screen.findByRole("dialog", { name: "调整头像" })).getByRole("button", { name: "使用" }));
    // The drawing behind it is a matter of its own.
    await user.click(within(dialog).getByRole("radio", { name: "背景图片" }));
    await user.click(within(dialog).getByRole("radio", { name: "玫瑰" }));
    await save(dialog, IMAGE);
    await waitFor(() => expect(shown("雾岛")).toBe(IMAGE));
    expect(card("雾岛").querySelector(".poster")?.classList.contains("k-rose")).toBe(true);

    dialog = await edit();
    await user.click(within(dialog).getByRole("button", { name: "移除头像" }));
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "选择头像" }));
    await save(dialog, null);
    await waitFor(() => expect(shown("雾岛")).toBeNull());
  });

  it("keeps the form as it was when the picture is refused or the cut-out is cancelled", async () => {
    const { user } = await open();
    await user.click(screen.getByRole("button", { name: "添加账号" }));
    const dialog = await screen.findByRole("dialog", { name: "添加账号" });
    choose(dialog, "broken.png");
    await screen.findByText(/打不开这张图片/);
    expect(screen.queryByRole("dialog", { name: "调整头像" })).toBeNull();

    choose(dialog, "me.png");
    await screen.findByRole("dialog", { name: "调整头像" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "调整头像" })).toBeNull());
    expect(screen.getByRole("dialog", { name: "添加账号" })).toBe(dialog);
    expect(within(dialog).queryByRole("button", { name: "移除头像" })).toBeNull();
  });

  it("moves with the pointer only while it is held down, also after an interrupted drag", async () => {
    const { user } = await open();
    await user.click(screen.getByRole("button", { name: "添加账号" }));
    const dialog = await screen.findByRole("dialog", { name: "添加账号" });
    const preview = async () => within(await screen.findByRole("dialog", { name: "调整头像" })).getByRole("img");
    choose(dialog, "me.png");
    let view = await preview();
    await waitFor(() => expect(draw).toHaveBeenCalledTimes(1));
    point(view, "pointerdown", 50);
    point(view, "pointermove", 40);
    await waitFor(() => expect(draw).toHaveBeenCalledTimes(2));
    // Closed with the button still down.
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "调整头像" })).toBeNull());

    choose(dialog, "other.png");
    view = await preview();
    await waitFor(() => expect(draw).toHaveBeenCalledTimes(3));
    point(view, "pointermove", 10);
    await new Promise((r) => setTimeout(r, 30));
    expect(draw).toHaveBeenCalledTimes(3);
  });
});
