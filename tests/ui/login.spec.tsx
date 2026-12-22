import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SAMPLES } from "../../src/dev/loginSamples";
import { Login, modules } from "../../src/login/Login";
import type { FromPage, Port, ToPage, ViewInfo } from "../../src/login/protocol";

function open(view: ViewInfo) {
  const sent: FromPage[] = [];
  let tell: (m: ToPage) => void = () => {};
  const port: Port = {
    send: (m) => sent.push(m),
    listen: (h) => ((tell = h), () => {}),
  };
  render(<Login port={port} />);
  const say = (m: ToPage) => act(() => tell(m));
  say({ t: "init", channel: "九游/UC" });
  say({ t: "view", view });
  return { sent, say };
}

const replies = (sent: FromPage[]) => sent.filter((m) => m.t === "reply");

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("channel login window", () => {
  it("sends the form once, and only when it is complete", async () => {
    const user = userEvent.setup();
    const { sent, say } = open(SAMPLES.form);
    expect(sent[0]).toEqual({ t: "ready" });
    expect(document.activeElement).toBe(screen.getByLabelText("账号"));
    await user.keyboard("me{Enter}");
    expect(screen.getByText("请填写密码。")).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByLabelText("密码"));
    await user.keyboard("pw{Enter}{Enter}");
    expect(replies(sent)).toEqual([{ t: "reply", action: "submit", values: [["account", "me"], ["password", "pw"]] }]);
    expect(screen.getByRole("button", { name: "正在登录" })).toBeTruthy();
    // The next view starts afresh, without the password.
    say({ t: "view", view: { ...SAMPLES.form, error: "密码不正确。" } as ViewInfo });
    expect(screen.getByRole("alert").textContent).toBe("密码不正确。");
    expect((screen.getByLabelText("密码") as HTMLInputElement).value).toBe("");
  });

  it("keeps the code button off until the time is up, also across views", () => {
    vi.useFakeTimers();
    const { sent, say } = open(SAMPLES.code);
    const button = () => screen.getByRole("button", { name: /重发|获取验证码/ }) as HTMLButtonElement;
    expect(button().textContent).toBe("42 秒后可重发");
    act(() => void vi.advanceTimersByTime(2000));
    say({ t: "view", view: { ...SAMPLES.code, cooldown: null } as ViewInfo });
    expect(button().textContent).toBe("40 秒后可重发");
    act(() => void vi.advanceTimersByTime(41_000));
    expect(button().disabled).toBe(false);
    act(() => button().click());
    expect(replies(sent)[0]).toMatchObject({ action: "send_code", values: [["area", "86"], ["phone", "13800000000"], ["code", ""]] });
  });

  it("offers the other ways and names the site of a web page", async () => {
    const user = userEvent.setup();
    const { sent, say } = open(SAMPLES.page);
    expect(screen.queryByRole("button", { name: "返回上一页" })).toBeNull();
    say({ t: "address", host: "sdk.example.com", secure: false, back: true });
    expect(screen.getByText("sdk.example.com")).toBeTruthy();
    expect(screen.getByText("未加密")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "返回上一页" }));
    await user.click(screen.getByRole("button", { name: "用手机上的游戏扫码" }));
    await user.click(screen.getByRole("button", { name: "用手机扫码登录" }));
    expect(sent.slice(1).filter((m) => m.t !== "drag")).toEqual([{ t: "back" }, { t: "scan" }, { t: "reply", action: "qr", values: [] }]);
  });

  it("lets the player choose an account", async () => {
    const user = userEvent.setup();
    const { sent } = open(SAMPLES.choose);
    await user.click(screen.getByRole("button", { name: /雾岛/ }));
    expect(replies(sent)).toEqual([{ t: "reply", action: "choose", values: [["id", "2"]] }]);
  });

  it("draws dark modules as bars", () => {
    expect(modules(3, "110001111")).toBe("M0 0h2v1h-2zM2 1h1v1h-1zM0 2h3v1h-3z");
  });
});
