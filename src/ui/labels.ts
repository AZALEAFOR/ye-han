// User-facing labels. Action labels are rendered in the serif on the primary button,
// so every string in this file is part of the serif subset (scripts/subset-fonts.mjs).
import type { LoginPhase, ServerMode, UserAction } from "../bridge/types";

export interface ActionContext {
  phase: LoginPhase;
  mode: ServerMode;
  hasProfile: boolean;
  stalled?: boolean;
}

const WAITING: LoginPhase[] = ["preparing", "starting_game", "awaiting_client"];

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
      return isWaitingPhase(ctx.phase) || ctx.stalled ? "取消等待" : "取消";
    case "focus_client":
      return "返回登录窗口";
    case "show_steps":
      return ctx.phase === "game_busy" ? "查看切换步骤" : "登录步骤";
    case "confirm_in_game":
      return "我已进入游戏";
    case "report_expired":
      return "提示已过期";
    case "relogin":
      return "重新登录";
    case "retry":
      return "重试";
    case "switch_account":
      return "切换账号";
    case "return_to_game":
      return "返回游戏";
    case "view_details":
      return "查看详情";
  }
}

/** Longer explanation shown on hover for the short labels in the login notice. */
export function actionHint(action: UserAction): string | undefined {
  switch (action) {
    case "confirm_in_game":
      return "登录由官方客户端完成，夜函无法代为判断。进入游戏后点这里记录结果。";
    case "report_expired":
      return "客户端提示登录已过期、需要重新登录时，点这里。";
    default:
      return undefined;
  }
}
