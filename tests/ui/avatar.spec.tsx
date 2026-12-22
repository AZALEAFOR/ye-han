// The player's own avatar: arithmetic of the cut-out, and the way from the file to the profile.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AVATAR_CUT, CARD_CUT, clampView, panView, sourceRect, ZOOM_MAX, zoomView, type CropView, type Size } from "../../src/ui/crop";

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

  it("cuts wide backgrounds in the proportions of a card", () => {
    // A wide player card fits as it is.
    expect(sourceRect({ width: 452, height: 128 }, middle, CARD_CUT)).toEqual({ x: 0, y: 0, width: 452, height: 128 });
    const tall = { width: 904, height: 1000 };
    expect(sourceRect(tall, middle, CARD_CUT)).toEqual({ x: 0, y: 372, width: 904, height: 256 });
    // Up by half of the preview's width; there is nothing to move to at the sides.
    const moved = clampView(panView(middle, tall, CARD_CUT, 0.3, -0.5), tall, CARD_CUT);
    expect(moved.x).toBe(0.5);
    expect(sourceRect(tall, moved, CARD_CUT).y).toBe(744);
  });
});

describe("own avatar", () => {
  const draw = vi.fn();
  beforeEach(() => {
    vi.resetModules();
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
    const { api } = await import("../../src/bridge/api");
    const { App } = await import("../../src/App");
    const { Store } = await import("../../src/state/store");
    const user = userEvent.setup();
    render(<App store={new Store()} />);
    return { api, user, home: await screen.findByRole("button", { name: /当前：晚枫/ }) };
  }
  const choose = (dialog: HTMLElement, name: string) => fireEvent.change(within(dialog).getByTestId("avatar-file"), { target: { files: [new File(["x"], name, { type: "image/png" })] } });
  /** jsdom has no PointerEvent. */
  const point = (el: Element, type: string, clientX: number) => fireEvent(el, Object.assign(new MouseEvent(type, { bubbles: true, button: 0, clientX, clientY: 50 }), { pointerId: 1 }));
  const shown = (el: Element) => el.querySelector("image")?.getAttribute("href") ?? null;

  it("is cut out, saved with a new account and shown at home", async () => {
    const { api, user } = await open();
    const create = vi.spyOn(api, "createProfile");
    await user.click(screen.getByRole("button", { name: "添加账号" }));
    const dialog = await screen.findByRole("dialog", { name: "添加账号" });
    expect(within(dialog).queryByRole("radio", { name: "自己的图片" })).toBeNull();

    choose(dialog, "me.png");
    const cropper = await screen.findByRole("dialog", { name: "调整头像" });
    // The preview is there before anything is touched.
    await waitFor(() => expect(draw).toHaveBeenCalledTimes(1));
    expect(draw.mock.lastCall?.slice(1)).toEqual([100, 0, 200, 200, 0, 0, 512, 512]);
    fireEvent.keyDown(within(cropper).getByRole("img"), { key: "ArrowRight" });
    await user.click(within(cropper).getByRole("button", { name: "使用" }));
    // The last drawing is the finished one: 256 px, moved to the right by the arrow key.
    const [, x, , side, , , , w, h] = draw.mock.lastCall as number[];
    expect([side, w, h]).toEqual([200, 256, 256]);
    expect(x).toBeCloseTo(108);

    const own = await within(dialog).findByRole("radio", { name: "自己的图片" });
    expect(own.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(own);
    await user.type(within(dialog).getByLabelText("备注名"), "新号");
    await user.click(within(dialog).getByRole("radio", { name: "安卓" }));
    await user.click(within(dialog).getByRole("button", { name: "保存" }));
    await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ remark: "新号", avatar_image: IMAGE })));
    expect(shown(await screen.findByRole("button", { name: /当前：新号/ }))).toBe(IMAGE);
  });

  it("can be changed later for a built-in one and back before saving", async () => {
    const { api, user } = await open();
    const update = vi.spyOn(api, "updateProfile");
    await user.click(screen.getByRole("button", { name: "管理账号" }));
    const manage = await screen.findByRole("dialog", { name: "管理账号" });
    const edit = async () => {
      await user.click(within(manage).getByRole("button", { name: "编辑「雾岛」" }));
      return screen.findByRole("dialog", { name: "编辑账号" });
    };
    const save = async (dialog: HTMLElement, image: string | null) => {
      await user.click(within(dialog).getByRole("button", { name: "保存" }));
      await waitFor(() => expect(update).toHaveBeenLastCalledWith("p-wudao", expect.objectContaining({ avatar_image: image })));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "编辑账号" })).toBeNull());
    };
    const row = () => within(manage).getByRole("button", { name: "编辑「雾岛」" }).closest("li")!;

    let dialog = await edit();
    choose(dialog, "me.png");
    await user.click(within(await screen.findByRole("dialog", { name: "调整头像" })).getByRole("button", { name: "使用" }));
    await user.click(within(dialog).getByRole("radio", { name: "玫瑰" }));
    expect(within(dialog).getByRole("radio", { name: "自己的图片" }).getAttribute("aria-checked")).toBe("false");
    await user.click(within(dialog).getByRole("radio", { name: "自己的图片" }));
    await save(dialog, IMAGE);
    expect(shown(row())).toBe(IMAGE);

    dialog = await edit();
    expect(within(dialog).getByRole("radio", { name: "自己的图片" }).getAttribute("aria-checked")).toBe("true");
    await user.click(within(dialog).getByRole("radio", { name: "玫瑰" }));
    await save(dialog, null);
    expect(shown(row())).toBeNull();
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
    expect(within(dialog).queryByRole("radio", { name: "自己的图片" })).toBeNull();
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
