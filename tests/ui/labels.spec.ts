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

  it("GameBusy shows 查看切换步骤, otherwise 登录步骤", () => {
    expect(actionLabel("show_steps", ctx("game_busy"))).toBe("查看切换步骤");
    expect(actionLabel("show_steps", ctx("awaiting_client"))).toBe("登录步骤");
  });

  it("cancel reads 取消等待 while waiting and 取消 otherwise", () => {
    expect(actionLabel("cancel", ctx("awaiting_client"))).toBe("取消等待");
    expect(actionLabel("cancel", ctx("preparing"))).toBe("取消等待");
    expect(actionLabel("cancel", ctx("expired"))).toBe("取消");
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
      confirm_in_game: "我已进入游戏",
      report_expired: "提示已过期",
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
    login: { request_id: null, phase: "idle", provider: null, profile_id: null, started_at: null, updated_at: null, failure: null, source: "none", stalled: false, message: "", detail: null, primary: "continue_login", actions: [], ...partial },
    game: { run: "not_running", pid: null, since: null, stage: "unknown", window_found: false },
    install: { status: install, game_dir: null, exe_path: null, source: null, signature_ok: true, issues: [], checked_at: 0 },
    network: "online",
    status_tone: "ok",
    status_text: "",
  };
}

describe("primary button model", () => {
  it("shows 正在打开… while a request has no primary action", () => {
    const m = primaryModel(snap({ phase: "starting_game", primary: null }), true, false, false);
    expect(m).toMatchObject({ look: "busy", label: "正在打开…", action: null });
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
  it("GameBusy primary reads 查看切换步骤", () => {
    expect(primaryModel(snap({ phase: "game_busy", primary: "show_steps" }), true, false, false).label).toBe("查看切换步骤");
  });
});
