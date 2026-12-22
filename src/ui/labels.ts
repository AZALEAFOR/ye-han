// User-facing labels. Action labels are rendered in the serif on the primary button,
// so every string in this file is part of the serif subset (scripts/subset-fonts.mjs).
import type { LoginPhase, ServerMode, UserAction } from "../bridge/types";

export interface ActionContext {
  phase: LoginPhase;
  mode: ServerMode;
  hasProfile: boolean;
}

const WAITING: LoginPhase[] = ["preparing", "signing_in", "starting_game", "entering"];

export function isWaitingPhase(phase: LoginPhase): boolean {
  return WAITING.includes(phase);
}

/** Label for an action button (ARCHITECTURE §3 「界面按钮文案」). */
export function actionLabel(action: UserAction, ctx: ActionContext): string {
  switch (action) {
    case "continue_login":
      return ctx.mode === "official" && !ctx.hasProfile ? "使用官服登录" : "继续登录";
    case "pick_channel":
      return "选择渠道";
    case "choose_install":
      return "选择安装位置";
    case "redetect":
      return "重新检测";
    case "cancel":
      return isWaitingPhase(ctx.phase) ? "取消登录" : ctx.phase === "failed" || ctx.phase === "cancelled" ? "知道了" : "取消";
    case "focus_client":
      return "返回登录窗口";
    case "show_steps":
      return "登录步骤";
    case "relogin":
      return "重新登录";
    case "retry":
      return "重试";
    case "switch_account":
      return ctx.phase === "in_game" ? "登录其他账号" : "切换账号";
    case "return_to_game":
      return "返回游戏";
    case "view_details":
      return "查看详情";
  }
}

/** Longer explanation shown on hover for the short labels in the login notice. */
export function actionHint(action: UserAction, ctx: ActionContext): string | undefined {
  if (action === "switch_account" && ctx.phase === "in_game") return "这个游戏会继续运行，再为另一个账号打开一个。";
  return undefined;
}
