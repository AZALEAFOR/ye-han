// What the buttons and cards say about a login.
import type { LoginPhase, LoginSnapshot, UserAction } from "../bridge/types";

const WAITING: LoginPhase[] = ["preparing", "signing_in", "starting_game", "entering"];

export function isWaitingPhase(phase: LoginPhase): boolean {
  return WAITING.includes(phase);
}

/** Label for an action button (ARCHITECTURE §3 「界面按钮文案」). */
export function actionLabel(action: UserAction, phase: LoginPhase): string {
  switch (action) {
    case "continue_login":
      return "登录";
    case "pick_channel":
      return "选择渠道";
    case "choose_install":
      return "选择安装位置";
    case "redetect":
      return "重新检测";
    case "cancel":
      return isWaitingPhase(phase) ? "取消登录" : phase === "failed" || phase === "cancelled" ? "知道了" : "取消";
    case "focus_client":
      return "返回登录窗口";
    case "show_steps":
      return "登录步骤";
    case "relogin":
      return "重新登录";
    case "retry":
      return "重试";
    case "switch_account":
      return "登录其他账号";
    case "return_to_game":
      return "返回游戏";
    case "view_details":
      return "查看详情";
  }
}

export interface CardState {
  /** "ready" and "again" have a button that signs in, "playing" one that returns to the game;
   *  "busy" has a turning ring. */
  look: "ready" | "again" | "busy" | "playing";
  button: string;
  /** Instead of the server, while there is something to say. */
  text: string | null;
  tone: "ok" | "warn" | "busy" | null;
  /** The ring can be pressed to stop. */
  stop: boolean;
}

/** What an account's card shows. `playing`: a client runs for it; `pending`: just clicked;
 *  `over`: its channel has ended. */
export function cardState(login: LoginSnapshot | undefined, playing: boolean, pending: boolean, over = false): CardState {
  const phase = login?.phase ?? "idle";
  const say = (look: CardState["look"], button: string, text: string | null, tone: CardState["tone"], stop = false): CardState => ({ look, button, text, tone, stop });
  switch (phase) {
    case "signed_out":
      return say("again", "登录", "需要重新登录", "warn");
    case "failed":
      return say("again", "重试", "登录没有完成", "warn");
    case "preparing":
    case "signing_in":
    case "starting_game":
    case "entering": {
      // The game waits for the player, not the other way round.
      if (login!.primary === "return_to_game") return say("playing", "返回", login!.stalled ? "等待游戏" : "请在游戏里点登录", "warn");
      const words = { preparing: "正在打开", signing_in: "等待你登录", starting_game: "正在启动游戏", entering: "正在进入游戏" };
      return say("busy", "", login!.stalled && phase === "starting_game" ? "等待游戏重新打开" : words[phase], null, login!.actions.includes("cancel"));
    }
    default:
      if (pending) return say("busy", "", "正在打开", null);
      if (playing) return say("playing", "返回", "游戏中", "ok");
      return over ? say("ready", "转官服", null, "warn") : say("ready", "登录", null, null);
  }
}
