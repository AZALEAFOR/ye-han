import { describe, expect, it } from "vitest";
import type { AppSnapshot, LoginPhase, UserAction } from "../../src/bridge/types";
import { actionLabel } from "../../src/ui/labels";
import { primaryModel } from "../../src/ui/Home";

const ctx = (phase: LoginPhase, mode: "official" | "channel" = "official", hasProfile = true) => ({ phase, mode, hasProfile });

describe("action → label", () => {
  it("uses 使用官服登录 only for the official server without a profile", () => {
    expect(actionLabel("continue_login", ctx("idle", "official", false))).toBe("使用官服登录");
    expect(actionLabel("continue_login", ctx("idle", "official", true))).toBe("继续登录");
    expect(actionLabel("continue_login", ctx("idle", "channel", false))).toBe("继续登录");
    expect(actionLabel("continue_login", ctx("cancelled", "channel", true))).toBe("继续登录");
  });

  it("cancel reads 取消登录 while waiting and 知道了 once it is over", () => {
    expect(actionLabel("cancel", ctx("preparing"))).toBe("取消登录");
    expect(actionLabel("cancel", ctx("signing_in"))).toBe("取消登录");
    expect(actionLabel("cancel", ctx("starting_game"))).toBe("取消登录");
    expect(actionLabel("cancel", ctx("failed"))).toBe("知道了");
    expect(actionLabel("cancel", ctx("cancelled"))).toBe("知道了");
    expect(actionLabel("cancel", ctx("idle"))).toBe("取消");
  });

  it("offers another account next to a running game", () => {
    expect(actionLabel("switch_account", ctx("in_game"))).toBe("登录其他账号");
    expect(actionLabel("switch_account", ctx("cancelled"))).toBe("切换账号");
  });

  it("maps every action to the documented label", () => {
    const expected: Record<UserAction, string> = {
      continue_login: "继续登录",
      pick_channel: "选择渠道",
      choose_install: "选择安装位置",
      redetect: "重新检测",
      cancel: "取消",
      focus_client: "返回登录窗口",
      show_steps: "登录步骤",
      relogin: "重新登录",
      retry: "重试",
      switch_account: "切换账号",
      return_to_game: "返回游戏",
      view_details: "查看详情",
    };
    for (const [a, label] of Object.entries(expected)) {
      expect(actionLabel(a as UserAction, ctx("idle"))).toBe(label);
    }
  });
});

function snap(partial: Partial<AppSnapshot["login"]>, install: AppSnapshot["install"]["status"] = "ready", mode: "official" | "channel" = "official"): AppSnapshot {
  return {
    revision: 1,
    selection: { mode, profile_id: null, channel: null },
    login: { request_id: null, phase: "idle", provider: null, profile_id: null, started_at: null, updated_at: null, failure: null, stalled: false, message: "", detail: null, primary: "continue_login", actions: [], ...partial },
    games: [],
    install: { status: install, game_dir: null, exe_path: null, source: null, signature_ok: true, issues: [], checked_at: 0 },
    network: "online",
    status_tone: "ok",
    status_text: "",
  };
}

describe("primary button model", () => {
  it("says what is going on while there is nothing to press", () => {
    const at = (phase: LoginPhase) => primaryModel(snap({ phase, primary: null }), true, false, false);
    expect(at("preparing")).toMatchObject({ look: "busy", label: "正在打开…", action: null });
    expect(at("starting_game")).toMatchObject({ look: "busy", label: "正在启动…", action: null });
    const closed = primaryModel(snap({ phase: "starting_game", primary: null, stalled: true }), true, false, false);
    expect(closed).toMatchObject({ look: "busy", label: "等待游戏…", action: null });
    expect(at("entering")).toMatchObject({ look: "busy", label: "正在登录…", action: null });
  });
  it("is a neutral loading look while the install is being checked", () => {
    const m = primaryModel(snap({}, "checking"), true, false, false);
    expect(m.look).toBe("checking");
    expect(m.action).toBeNull();
  });
  it("pick_channel is an enabled 选择渠道 when the chooser is closed, disabled 继续登录 while it is open", () => {
    const s = snap({ primary: "pick_channel" }, "ready", "channel");
    expect(primaryModel(s, false, false, false)).toMatchObject({ look: "ready", label: "选择渠道", action: "pick_channel" });
    expect(primaryModel(s, false, true, false)).toMatchObject({ look: "disabled", label: "继续登录", action: null });
  });
  it("brings the open login window or game to the front", () => {
    expect(primaryModel(snap({ phase: "signing_in", primary: "focus_client" }), true, false, false).label).toBe("返回登录窗口");
    expect(primaryModel(snap({ phase: "entering", primary: "return_to_game" }), true, false, false)).toMatchObject({ look: "ready", label: "返回游戏" });
    expect(primaryModel(snap({ phase: "in_game", primary: "return_to_game" }), true, false, false).label).toBe("返回游戏");
  });
});
