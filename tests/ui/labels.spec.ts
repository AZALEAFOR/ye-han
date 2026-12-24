// What cards, buttons and the login bar say in every phase.
import { describe, expect, it, vi } from "vitest";
import type { AppSnapshot, GameClient, LoginPhase, LoginSnapshot, Profile, UserAction } from "../../src/bridge/types";
import { mockProviders } from "../../src/dev/mockBackend";
import { barView } from "../../src/ui/Home";
import { actionLabel, cardState } from "../../src/ui/labels";

const login = (partial: Partial<LoginSnapshot> = {}): LoginSnapshot => ({
  request_id: null,
  phase: "idle",
  provider: null,
  profile_id: null,
  started_at: null,
  updated_at: null,
  failure: null,
  stalled: false,
  message: "",
  detail: null,
  primary: "continue_login",
  actions: [],
  ...partial,
});

describe("action → label", () => {
  it("cancel reads 取消登录 while waiting and 知道了 once it is over", () => {
    for (const phase of ["preparing", "signing_in", "starting_game", "entering"] as LoginPhase[]) expect(actionLabel("cancel", phase)).toBe("取消登录");
    expect(actionLabel("cancel", "failed")).toBe("知道了");
    expect(actionLabel("cancel", "cancelled")).toBe("知道了");
    expect(actionLabel("cancel", "idle")).toBe("取消");
  });

  it("maps every action to a label", () => {
    const expected: Record<UserAction, string> = {
      continue_login: "登录",
      pick_channel: "选择渠道",
      choose_install: "选择安装位置",
      redetect: "重新检测",
      cancel: "取消",
      focus_client: "返回登录窗口",
      show_steps: "登录步骤",
      relogin: "重新登录",
      retry: "重试",
      switch_account: "登录其他账号",
      return_to_game: "返回游戏",
      view_details: "查看详情",
    };
    for (const [a, label] of Object.entries(expected)) expect(actionLabel(a as UserAction, "idle")).toBe(label);
  });
});

describe("card", () => {
  const at = (partial: Partial<LoginSnapshot>, playing = false, pending = false) => cardState(login(partial), playing, pending);

  it("is ready until something happens", () => {
    expect(cardState(undefined, false, false)).toEqual({ look: "ready", button: "登录", text: null, tone: null, stop: false });
    expect(at({ phase: "cancelled" })).toMatchObject({ look: "ready", button: "登录", text: null });
  });
  it("answers the click at once", () => {
    expect(cardState(undefined, false, true)).toMatchObject({ look: "busy", text: "正在打开", stop: false });
  });
  it("says what is going on, and can be stopped only when the login can", () => {
    const busy = (phase: LoginPhase, more: Partial<LoginSnapshot> = {}) => at({ phase, primary: null, actions: ["cancel"], ...more });
    expect(busy("preparing")).toMatchObject({ look: "busy", text: "正在打开", stop: true });
    expect(busy("signing_in")).toMatchObject({ look: "busy", text: "等待你登录", stop: true });
    expect(busy("starting_game")).toMatchObject({ look: "busy", text: "正在启动游戏" });
    expect(busy("starting_game", { stalled: true })).toMatchObject({ look: "busy", text: "等待游戏重新打开" });
    expect(busy("entering", { actions: [] })).toMatchObject({ look: "busy", text: "正在进入游戏", stop: false });
  });
  it("sends the player to the game when the game waits", () => {
    expect(at({ phase: "entering", primary: "return_to_game" })).toMatchObject({ look: "playing", button: "返回", text: "请在游戏里点登录", tone: "warn" });
  });
  it("marks running games and logins that need another try", () => {
    expect(cardState(undefined, true, false)).toMatchObject({ look: "playing", button: "返回", text: "游戏中", tone: "ok" });
    expect(at({ phase: "failed" })).toMatchObject({ look: "again", button: "重试", tone: "warn" });
    expect(at({ phase: "signed_out" }, true)).toMatchObject({ look: "again", button: "登录", text: "需要重新登录" });
  });
});

describe("login bar", () => {
  const profiles = [{ id: "a", remark: "晚枫", mode: "official", channel: null, role_platform: null, avatar: "moon", avatar_image: null }] as unknown as Profile[];
  const game = (pid: number, profile_id: string | null): GameClient => ({ pid, since: 0, stage: "lobby", request_id: null, provider: profile_id ? { kind: "official" } : null, profile_id });
  const on = { action: vi.fn(), focus: vi.fn(), games: vi.fn() };
  const bar = (partial: Partial<AppSnapshot>) =>
    barView(
      {
        snapshot: {
          revision: 1,
          selection: { mode: "official", profile_id: "a", channel: null },
          login: login(),
          logins: [],
          games: [],
          install: { status: "ready", game_dir: null, exe_path: null, source: null, signature_ok: true, issues: [], checked_at: 0 },
          network: "online",
          status_tone: "ok",
          status_text: "",
          ...partial,
        },
        profiles,
        cards: {},
        providers: mockProviders(),
      },
      on,
    );
  const labels = (v: ReturnType<typeof bar>) => v?.buttons.map((b) => (b.main ? `[${b.label}]` : b.label));

  it("stays away while there is nothing to say", () => {
    expect(bar({})).toBeNull();
  });
  it("puts 取消 first and the main button last, and leaves other accounts to the wall", () => {
    const v = bar({ login: login({ phase: "signing_in", profile_id: "a", provider: { kind: "official" }, primary: "focus_client", actions: ["focus_client", "switch_account", "show_steps", "cancel"], message: "请登录。", detail: "可用手机号。" }) });
    expect(v).toMatchObject({ name: "晚枫", text: "请登录。可用手机号。", tone: "busy" });
    expect(labels(v)).toEqual(["取消登录", "登录步骤", "[返回登录窗口]"]);
    v!.buttons[0].run();
    expect(on.action).toHaveBeenLastCalledWith("cancel");
  });
  it("shows failures and the way out", () => {
    const v = bar({ login: login({ phase: "failed", profile_id: "a", provider: { kind: "official" }, primary: "retry", actions: ["retry", "view_details", "cancel"], message: "连不上。" }) });
    expect(v?.tone).toBe("error");
    expect(labels(v)).toEqual(["知道了", "查看详情", "[重试]"]);
  });
  it("helps to find the game", () => {
    const install = (status: "missing" | "invalid") => bar({ install: { status, game_dir: null, exe_path: null, source: null, signature_ok: false, issues: [], checked_at: 0 } });
    expect(install("missing")?.name).toBe("没有找到第五人格");
    expect(install("invalid")?.name).toBe("游戏文件不可用");
    expect(labels(install("missing"))).toEqual(["去官网下载", "重新检测", "[选择安装位置]"]);
  });
  it("leads back to one game, or to the list of several", () => {
    const one = bar({ games: [game(7, "a")] });
    expect(one?.name).toBe("晚枫");
    one!.buttons[0].run();
    expect(on.focus).toHaveBeenCalledWith(7);
    const two = bar({ games: [game(7, "a"), game(8, null)] });
    expect(two).toMatchObject({ name: "2 个游戏运行中", text: "晚枫、其他方式启动的游戏" });
    two!.buttons[0].run();
    expect(on.games).toHaveBeenCalledTimes(1);
    // Also while one of them is the login on screen.
    expect(labels(bar({ games: [game(7, "a"), game(8, null)], login: login({ phase: "in_game", profile_id: "a", provider: { kind: "official" }, primary: "return_to_game", actions: ["return_to_game", "switch_account"] }) }))).toEqual(["全部 2 个", "[返回游戏]"]);
  });
});
