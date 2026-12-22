// Development-only in-memory backend. Reachable ONLY through the `import.meta.env.DEV`
// branch in src/bridge/api.ts — production bundles never contain this module.
// Scenario: `?scenario=` empty | single | multi | same-name-cross-channel | long-name |
// not-installed | checking | game-running | offline | waiting | stalled | expired |
// confirmed | busy | channel-open.  Extra: `&health=newer|corrupt|migrated`.
import type { Backend } from "../bridge/api";
import type {
  ActionOutcome,
  AppSnapshot,
  AvatarKind,
  BackupInfo,
  Bootstrap,
  Capability,
  CapabilityKind,
  CapabilityLevel,
  ChannelId,
  DataHealth,
  DiagnosticsReport,
  InstallationReport,
  LoginSnapshot,
  Profile,
  ProfileInput,
  ProviderInfo,
  ProviderRef,
  Selection,
  Settings,
  SettingsPatch,
  UiEffect,
  UserAction,
} from "../bridge/types";

export const MOCK_MARKER = "YEHAN_DEV_MOCK_BACKEND";

type Listener = (payload: unknown) => void;

function caps(levels: Partial<Record<CapabilityKind, [CapabilityLevel, string]>>): Capability[] {
  const order: CapabilityKind[] = ["select_channel", "open_auth", "reuse_session", "pick_account", "reauth", "confirm_result"];
  return order
    .filter((k) => levels[k])
    .map((k) => ({ kind: k, level: levels[k]![0], evidence: levels[k]![1] }));
}

const CHANNELS: [ChannelId, string, string, string[], boolean][] = [
  ["bilibili", "哔哩哔哩", "哔", ["bilibili", "bili", "b站", "blbl", "哔哩"], false],
  ["xiaomi", "小米", "米", ["xiaomi", "mi", "xm"], false],
  ["huawei", "华为", "华", ["huawei", "hw"], false],
  ["oppo", "OPPO", "O", ["oppo", "op", "欧珀"], false],
  ["vivo", "vivo", "v", ["vivo", "vv", "步步高"], false],
  ["honor", "荣耀", "荣", ["honor", "rongyao", "ry"], false],
  ["m4399", "4399", "43", ["4399", "sisansanjiu"], false],
  ["qq", "QQ 登录", "Q", ["qq", "腾讯", "tengxun", "tx"], false],
  ["wechat", "微信登录", "微", ["wechat", "weixin", "wx"], false],
  ["uc", "九游 / UC", "九", ["uc", "jiuyou", "jy", "9游"], false],
  ["qihoo", "360", "奇", ["360", "qihoo", "奇虎", "qh"], false],
  ["baidu", "百度旧版", "百", ["baidu", "bd", "百度"], true],
  ["lenovo", "联想", "联", ["lenovo", "lianxiang", "lx"], true],
  ["guopan", "果盘", "果", ["guopan", "gp", "xx助手"], true],
];

export function mockProviders(): ProviderInfo[] {
  const official: ProviderInfo = {
    id: "official",
    provider: { kind: "official" },
    display_name: "网易官服",
    aliases: ["官服", "网易", "netease", "gf", "wy"],
    category: "official_server",
    monogram: "网",
    route: "client_account",
    capabilities: caps({
      open_auth: ["user_action", "夜函直接启动游戏，登录在官方客户端内完成。"],
      reuse_session: ["unverified", "客户端可能沿用其保留的登录状态，夜函不读取也不复制凭据。"],
      pick_account: ["user_action", "在客户端的账号界面中选择或切换账号。"],
      reauth: ["user_action", "登录过期时，需要在客户端内重新确认。"],
      confirm_result: ["user_action", "是否已进入游戏由你点击「我已进入游戏」确认。"],
    }),
    verification: "implemented_unverified",
    applicability: { state: "confirmed", evidence: "第五人格 PC 客户端提供网易账号登录。" },
    guide: [
      { title: "打开游戏", detail: "点击「继续登录」，夜函直接启动第五人格。" },
      { title: "在客户端登录", detail: "在客户端的登录界面选择与档案一致的网易账号，并确认角色所在平台（安卓或 iOS）。" },
      { title: "回到夜函确认", detail: "进入游戏后可点击「我已进入游戏」，夜函只记录这次由你确认的结果。" },
    ],
    limitations: ["夜函不会替你输入密码，也不会自动点击客户端中的任何按钮。", "客户端是否沿用上次登录由官方决定。"],
  };
  const channels: ProviderInfo[] = CHANNELS.map(([id, name, mono, aliases, firstBatch]) => ({
    id: `channel:${id}`,
    provider: { kind: "channel", channel: id },
    display_name: name,
    aliases,
    category: id === "qq" || id === "wechat" ? "login_method" : "publisher",
    monogram: mono,
    route: "mobile_scan",
    capabilities: caps({
      select_channel: [firstBatch ? "direct" : "unverified", firstBatch ? "离线测试中可按所选渠道打开对应入口。" : "入口线索来自原版模块名，尚未核实。"],
      open_auth: ["user_action", "客户端显示二维码，需要用对应渠道版手机客户端扫码。"],
      reuse_session: ["unverified", "没有实号，未验证是否沿用登录状态。"],
      pick_account: ["user_action", "在手机端确认要登录的账号。"],
      reauth: ["user_action", "过期后需重新扫码确认。"],
      confirm_result: ["user_action", "是否已进入游戏由你确认。"],
    }),
    verification: firstBatch ? "implemented_unverified" : "pending_review",
    applicability: firstBatch
      ? { state: "confirmed", evidence: "原版 v6.3.4 发布说明列出了第五人格的该渠道。" }
      : { state: "unconfirmed", note: "仅有原版模块名线索，是否适用于第五人格尚待核实。" },
    guide: [
      { title: "选择渠道", detail: `确认你的角色属于「${name}」渠道服。` },
      { title: "打开游戏", detail: "点击「继续登录」，夜函打开第五人格并选择该渠道。" },
      { title: "手机扫码", detail: `电脑客户端显示二维码后，用${name}版手机客户端扫码并确认。` },
      { title: "回到夜函确认", detail: "进入游戏后可点击「我已进入游戏」。" },
    ],
    limitations: ["无法在电脑端代替手机扫码。", "尚无实号验证，以客户端实际显示为准。"],
  }));
  return [official, ...channels];
}

const now = () => Date.now();

function mkProfile(id: string, remark: string, mode: Profile["mode"], channel: ChannelId | null, platform: Profile["role_platform"], avatar: AvatarKind, order: number, note: string | null = null): Profile {
  const t = now() - (10 - order) * 86_400_000;
  return { id, remark, note, mode, channel, role_platform: platform, avatar, sort_order: order, created_at: t, updated_at: t, last_selected_at: null, last_confirmed_at: null, deleted_at: null };
}

function defaultSettings(): Settings {
  return {
    game_dir: null,
    close_behavior: "exit",
    tray_after_launch: false,
    motion: "system",
    observe_client_log: true,
    network_check: true,
    last_mode: "official",
    last_official_profile: null,
    last_channel_profile: null,
    last_channel_guest: null,
    recent_channels: [],
    first_run_done: true,
  };
}

function readyInstall(): InstallationReport {
  return {
    status: "ready",
    game_dir: "D:\\Games\\第五人格",
    exe_path: "D:\\Games\\第五人格\\dwrg.exe",
    source: "install_record",
    signature_ok: true,
    issues: [],
    checked_at: now(),
  };
}

function idleLogin(): LoginSnapshot {
  return { request_id: null, phase: "idle", provider: null, profile_id: null, started_at: null, updated_at: null, failure: null, source: "none", stalled: false, message: "", detail: null, primary: null, actions: [] };
}

class MockState {
  revision = 1;
  profiles: Profile[] = [];
  settings = defaultSettings();
  install = readyInstall();
  network: AppSnapshot["network"] = "online";
  gameRunning = false;
  selection: Selection = { mode: "official", profile_id: null, channel: null };
  login: LoginSnapshot = idleLogin();
  health: DataHealth = { state: "healthy" };
  nextRequest = 1;
  pendingUi: UiEffect | null = null;
  backups: BackupInfo[] = [
    { file_name: "yehan-20261220-2130.db", created_at: now() - 2 * 86_400_000, schema_version: 1, size_bytes: 24_576 },
    { file_name: "yehan-20261221-0915.db", created_at: now() - 86_400_000, schema_version: 1, size_bytes: 28_672 },
  ];
  providers = mockProviders();
}

export function createMockBackend(): Backend {
  console.info(`[${MOCK_MARKER}] 夜函界面预览使用开发数据源`);
  const params = new URLSearchParams(window.location.search);
  const scenario = params.get("scenario") ?? "multi";
  const s = new MockState();
  const listeners = new Map<string, Set<Listener>>();
  const timers: number[] = [];

  const emit = (event: string, payload: unknown) => listeners.get(event)?.forEach((l) => l(payload));
  const providerRef = (): ProviderRef | null =>
    s.selection.mode === "official" ? { kind: "official" } : s.selection.channel ? { kind: "channel", channel: s.selection.channel } : null;
  const providerInfo = () => {
    const ref = providerRef();
    if (!ref) return null;
    return s.providers.find((p) => JSON.stringify(p.provider) === JSON.stringify(ref)) ?? null;
  };

  function idleFor(): LoginSnapshot {
    const base = idleLogin();
    if (s.install.status === "checking") return base;
    if (s.install.status === "missing" || s.install.status === "invalid")
      return { ...base, message: "没有找到第五人格，请选择安装位置。", primary: "choose_install", actions: ["redetect"] };
    if (s.selection.mode === "channel" && !s.selection.channel) return { ...base, primary: "pick_channel" };
    if (s.gameRunning) return { ...base, message: "游戏运行中。", primary: "return_to_game", actions: ["continue_login"] };
    return { ...base, primary: "continue_login" };
  }

  function statusOf(): Pick<AppSnapshot, "status_tone" | "status_text"> {
    const l = s.login;
    if (s.install.status === "checking") return { status_tone: "busy", status_text: "正在检测游戏…" };
    if (l.phase === "failed") return { status_tone: "error", status_text: l.message };
    if (l.phase === "expired") return { status_tone: "warn", status_text: "登录已过期" };
    if (l.phase === "game_busy") return { status_tone: "warn", status_text: "游戏运行中，当前角色未确认" };
    if (l.phase === "confirmed") return { status_tone: "ok", status_text: "已进入游戏（由你确认）" };
    if (l.phase === "cancelled") return { status_tone: "neutral", status_text: "已取消登录" };
    if (l.phase !== "idle") {
      const words: Record<string, string> = { preparing: "正在准备", starting_game: "正在启动游戏", awaiting_client: "等待你在客户端确认" };
      return { status_tone: l.stalled ? "warn" : "busy", status_text: l.stalled ? "等待中，没有看到登录窗口" : words[l.phase] ?? l.message };
    }
    if (s.install.status === "missing") return { status_tone: "error", status_text: "没有找到游戏" };
    if (s.install.status === "invalid") return { status_tone: "error", status_text: "游戏文件不完整或签名不符" };
    if (s.network === "offline") return { status_tone: "warn", status_text: "网络不可用" };
    if (s.gameRunning) return { status_tone: "ok", status_text: "游戏运行中" };
    return { status_tone: "ok", status_text: "已找到游戏" };
  }

  function snapshot(): AppSnapshot {
    return {
      revision: s.revision,
      selection: { ...s.selection },
      login: { ...s.login, actions: [...s.login.actions] },
      game: { run: s.gameRunning ? "running" : "not_running", pid: s.gameRunning ? 18_244 : null, since: s.gameRunning ? now() - 600_000 : null, stage: s.gameRunning ? "sdk_ready" : "unknown", window_found: s.gameRunning },
      install: { ...s.install },
      network: s.network,
      ...statusOf(),
    };
  }

  function push() {
    s.revision += 1;
    emit("yehan://state", snapshot());
    return snapshot();
  }

  function setLogin(partial: Partial<LoginSnapshot>) {
    s.login = { ...s.login, ...partial, updated_at: now() };
  }

  function clearTimers() {
    while (timers.length) window.clearTimeout(timers.pop());
  }

  function begin(): AppSnapshot {
    if (s.login.request_id !== null && !["idle", "cancelled", "failed", "expired", "confirmed", "game_busy"].includes(s.login.phase)) return snapshot();
    clearTimers();
    const rid = s.nextRequest++;
    s.login = { ...idleLogin(), request_id: rid, phase: "preparing", provider: providerRef(), profile_id: s.selection.profile_id, started_at: now(), message: "正在检查游戏与网络…", actions: ["cancel"] };
    if (s.selection.channel && !s.settings.recent_channels.includes(s.selection.channel)) {
      s.settings.recent_channels = [s.selection.channel, ...s.settings.recent_channels].slice(0, 6);
      emit("yehan://settings", { ...s.settings });
    }
    timers.push(window.setTimeout(() => {
      if (s.login.request_id !== rid) return;
      if (s.network === "offline") {
        setLogin({ phase: "failed", failure: "network_unavailable", message: "暂时连不上服务，已保留你的选择。", detail: "网络检测未通过（模拟）。", primary: "retry", actions: ["view_details"] });
      } else {
        setLogin({ phase: "starting_game", message: "正在启动第五人格…", primary: null, actions: ["cancel"] });
      }
      push();
    }, 700));
    timers.push(window.setTimeout(() => {
      if (s.login.request_id !== rid || s.login.phase !== "starting_game") return;
      s.gameRunning = true;
      setLogin({ phase: "awaiting_client", message: "请在客户端确认登录。", detail: s.selection.mode === "channel" ? "客户端会显示二维码，请用对应渠道的手机客户端扫码。" : "在客户端中选择与档案一致的网易账号。", primary: "focus_client", actions: ["confirm_in_game", "show_steps", "report_expired", "cancel"] });
      push();
    }, 2600));
    return push();
  }

  function deriveSelectionChange(sel: Selection) {
    clearTimers();
    s.selection = { ...sel };
    if (sel.profile_id) {
      const p = s.profiles.find((x) => x.id === sel.profile_id);
      if (p) p.last_selected_at = now();
    }
    s.settings.last_mode = sel.mode;
    if (sel.mode === "official") s.settings.last_official_profile = sel.profile_id;
    else {
      s.settings.last_channel_profile = sel.profile_id;
      s.settings.last_channel_guest = sel.profile_id ? null : sel.channel;
    }
    if (s.gameRunning && s.login.profile_id !== sel.profile_id && s.login.phase !== "idle") {
      s.login = { ...idleLogin(), request_id: null, phase: "game_busy", provider: providerRef(), profile_id: sel.profile_id, message: "游戏已运行，尚未确认当前角色。", detail: "夜函不会结束正在运行的游戏。请在游戏内退出当前账号后再登录所选档案。", primary: "show_steps", actions: ["return_to_game"] };
    } else {
      s.login = idleFor();
    }
  }

  function perform(action: UserAction, rid: number | null): ActionOutcome {
    const stale = rid !== null && s.login.request_id !== null && rid !== s.login.request_id;
    if (stale) return { snapshot: snapshot(), ui: null };
    let ui: UiEffect | null = null;
    switch (action) {
      case "continue_login":
      case "retry":
      case "relogin":
        return { snapshot: begin(), ui: null };
      case "cancel":
        clearTimers();
        setLogin({ phase: "cancelled", message: "已取消登录。", detail: null, primary: "continue_login", actions: ["switch_account"], stalled: false });
        break;
      case "confirm_in_game":
        setLogin({ phase: "confirmed", source: "user", message: "已进入游戏（由你确认）。", detail: null, primary: "return_to_game", actions: ["switch_account"] });
        {
          const p = s.profiles.find((x) => x.id === s.selection.profile_id);
          if (p) p.last_confirmed_at = now();
        }
        break;
      case "report_expired":
        setLogin({ phase: "expired", message: "登录已过期，请在客户端重新确认。", detail: null, primary: "relogin", actions: ["cancel"] });
        break;
      case "pick_channel":
        ui = { kind: "open_channel_picker" };
        break;
      case "switch_account":
        ui = { kind: "open_profile_picker" };
        break;
      case "choose_install":
        ui = { kind: "open_install_picker" };
        break;
      case "view_details":
        ui = { kind: "open_diagnostics" };
        break;
      case "show_steps":
        ui = { kind: "show_steps", provider_id: providerInfo()?.id ?? "official" };
        break;
      case "redetect":
        s.install = { ...readyInstall(), status: s.install.status === "missing" ? "missing" : "ready" };
        if (s.login.phase === "idle") s.login = idleFor();
        break;
      default:
        break; // focus_client / return_to_game: window focus only
    }
    return { snapshot: push(), ui };
  }

  function emitProfiles() {
    emit("yehan://profiles", s.profiles.filter((p) => !p.deleted_at).sort((a, b) => a.sort_order - b.sort_order));
  }

  function validate(input: ProfileInput) {
    if (!input.remark.trim()) throw { code: "invalid_input", message: "请填写备注名。" };
    if (input.mode === "channel" && !input.channel) throw { code: "invalid_input", message: "渠道服档案需要选择渠道。" };
  }

  // ---------- scenarios ----------
  const P = {
    wanfeng: mkProfile("p-wanfeng", "晚枫", "official", null, "android", "moon", 1, "主号，常玩监管者"),
    wudao: mkProfile("p-wudao", "雾岛", "official", null, "ios", "swallow", 2),
    laixin: mkProfile("p-laixin", "来信", "channel", "bilibili", null, "envelope", 3),
    changye: mkProfile("p-changye", "长夜", "channel", "xiaomi", "android", "lantern", 4),
  };
  const multi = () => {
    s.profiles = [P.wanfeng, P.wudao, P.laixin, P.changye];
    s.settings.recent_channels = ["bilibili", "xiaomi", "huawei", "oppo", "vivo", "honor"];
    s.selection = { mode: "official", profile_id: "p-wanfeng", channel: null };
    s.settings.last_official_profile = "p-wanfeng";
    s.settings.last_channel_profile = "p-laixin";
  };
  const waitingLogin = (phase: LoginSnapshot["phase"], extra: Partial<LoginSnapshot>) => {
    s.gameRunning = phase !== "starting_game";
    s.login = { ...idleLogin(), request_id: 7, phase, provider: { kind: "official" }, profile_id: s.selection.profile_id, started_at: now() - 40_000, updated_at: now(), ...extra };
    s.nextRequest = 8;
  };
  switch (scenario) {
    case "empty":
      s.settings.first_run_done = false;
      break;
    case "single":
      s.profiles = [P.wanfeng];
      s.selection = { mode: "official", profile_id: "p-wanfeng", channel: null };
      s.settings.last_official_profile = "p-wanfeng";
      break;
    case "same-name-cross-channel":
      s.profiles = [P.wanfeng, { ...mkProfile("p-wanfeng-b", "晚枫", "channel", "bilibili", "android", "raven", 2), note: "B 服小号" }, P.wudao];
      s.selection = { mode: "official", profile_id: "p-wanfeng", channel: null };
      s.settings.last_channel_profile = "p-wanfeng-b";
      s.settings.recent_channels = ["bilibili"];
      break;
    case "long-name":
      s.profiles = [mkProfile("p-long", "雾都夜行人·月光下迟迟未寄出的第十三封长信与回声", "official", null, "android", "quill", 1), P.wudao, mkProfile("p-long-c", "AVeryLongChannelNicknameWithoutAnySpacesAtAll_2026", "channel", "huawei", null, "compass", 3)];
      s.selection = { mode: "official", profile_id: "p-long", channel: null };
      s.settings.last_channel_profile = "p-long-c";
      break;
    case "not-installed":
      multi();
      s.install = { ...readyInstall(), status: "missing", game_dir: null, exe_path: null, source: null, signature_ok: false, issues: ["dir_missing"] };
      break;
    case "checking":
      multi();
      s.install = { ...readyInstall(), status: "checking", game_dir: null, exe_path: null, source: null };
      timers.push(window.setTimeout(() => {
        if (params.get("settle") !== "1") return;
        s.install = readyInstall();
        s.login = idleFor();
        push();
      }, 1800));
      break;
    case "game-running":
      multi();
      s.gameRunning = true;
      break;
    case "offline":
      multi();
      s.network = "offline";
      s.login = { ...idleLogin(), request_id: 3, phase: "failed", failure: "network_unavailable", provider: { kind: "official" }, profile_id: "p-wanfeng", message: "暂时连不上服务，已保留你的选择。", detail: "无法连接到网易登录服务（连接超时）。", primary: "retry", actions: ["view_details"] };
      s.nextRequest = 4;
      break;
    case "waiting":
      multi();
      waitingLogin("awaiting_client", { message: "请在客户端确认登录。", detail: "在客户端中选择与档案一致的网易账号。", primary: "focus_client", actions: ["confirm_in_game", "show_steps", "report_expired", "cancel"] });
      break;
    case "stalled":
      multi();
      waitingLogin("starting_game", { stalled: true, message: "没有看到登录窗口？", detail: "游戏可能仍在后台启动，或被其他窗口遮挡。", primary: "focus_client", actions: ["redetect", "cancel"] });
      break;
    case "expired":
      multi();
      waitingLogin("expired", { message: "登录已过期，请在客户端重新确认。", primary: "relogin", actions: ["cancel"] });
      break;
    case "confirmed":
      multi();
      waitingLogin("confirmed", { source: "user", message: "已进入游戏（由你确认）。", primary: "return_to_game", actions: ["switch_account"] });
      break;
    case "busy":
      multi();
      s.gameRunning = true;
      s.selection = { mode: "official", profile_id: "p-wudao", channel: null };
      s.login = { ...idleLogin(), phase: "game_busy", provider: { kind: "official" }, profile_id: "p-wudao", message: "游戏已运行，尚未确认当前角色。", detail: "夜函不会结束正在运行的游戏。", primary: "show_steps", actions: ["return_to_game"] };
      break;
    case "channel-open":
      multi();
      s.settings.recent_channels = ["bilibili", "xiaomi", "huawei", "oppo", "vivo", "honor"];
      s.settings.last_channel_profile = null;
      s.selection = { mode: "channel", profile_id: null, channel: null };
      s.settings.last_mode = "channel";
      s.pendingUi = { kind: "open_channel_picker" };
      break;
    case "multi":
    default:
      multi();
  }
  const health = params.get("health");
  if (health === "newer") s.health = { state: "newer_version", found: 4, supported: 2 };
  if (health === "corrupt") s.health = { state: "recovered_from_corrupt", preserved: "yehan.corrupt-20261222-0210.db" };
  if (health === "migrated") s.health = { state: "migrated", from_version: 1, to_version: 2, backup: "yehan-before-v2.db" };
  if (s.login.phase === "idle") s.login = idleFor();

  const delay = <T,>(v: T, ms = 120) => new Promise<T>((r) => window.setTimeout(() => r(v), ms));

  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    bootstrap: (): Bootstrap => ({
      app: { name: "夜函", version: "0.1.0", build: "dev", data_dir: "C:\\Users\\玩家\\AppData\\Roaming\\com.yehan.launcher", log_dir: "C:\\Users\\玩家\\AppData\\Roaming\\com.yehan.launcher\\logs" },
      health: s.health,
      settings: { ...s.settings },
      profiles: s.profiles.filter((p) => !p.deleted_at),
      providers: s.providers,
      snapshot: snapshot(),
    }),
    get_snapshot: () => snapshot(),
    ui_ready: () => {
      if (s.pendingUi) {
        const e = s.pendingUi;
        s.pendingUi = null;
        window.setTimeout(() => emit("yehan://ui", e), 250);
      }
      return null;
    },
    select: (a) => {
      deriveSelectionChange(a.selection as Selection);
      emit("yehan://settings", { ...s.settings });
      return push();
    },
    begin_login: () => begin(),
    cancel_login: (a) => perform("cancel", a.request_id as number).snapshot,
    perform_action: (a) => perform(a.action as UserAction, (a.request_id as number | null) ?? null),
    list_profiles: () => s.profiles.filter((p) => !p.deleted_at),
    list_removed_profiles: () => s.profiles.filter((p) => p.deleted_at).sort((a, b) => (b.deleted_at ?? 0) - (a.deleted_at ?? 0)),
    create_profile: (a) => {
      const input = a.input as ProfileInput;
      validate(input);
      const p: Profile = { ...mkProfile(`p-${now().toString(36)}`, input.remark.trim(), input.mode, input.channel, input.role_platform, input.avatar, s.profiles.length + 1, input.note) };
      s.profiles.push(p);
      emitProfiles();
      return p;
    },
    update_profile: (a) => {
      const input = a.input as ProfileInput;
      validate(input);
      const p = s.profiles.find((x) => x.id === a.id);
      if (!p) throw { code: "not_found", message: "没有找到这个档案。" };
      Object.assign(p, input, { remark: input.remark.trim(), updated_at: now() });
      emitProfiles();
      if (s.selection.profile_id === p.id && (p.mode !== s.selection.mode || p.channel !== s.selection.channel)) {
        deriveSelectionChange({ mode: p.mode, profile_id: p.id, channel: p.channel });
        push();
      }
      return p;
    },
    remove_profile: (a) => {
      const p = s.profiles.find((x) => x.id === a.id);
      if (!p) throw { code: "not_found", message: "没有找到这个档案。" };
      p.deleted_at = now();
      if (s.selection.profile_id === p.id) {
        deriveSelectionChange({ mode: s.selection.mode, profile_id: null, channel: s.selection.mode === "channel" ? p.channel : null });
        push();
      }
      emitProfiles();
      return p;
    },
    restore_profile: (a) => {
      const p = s.profiles.find((x) => x.id === a.id);
      if (!p) throw { code: "not_found", message: "没有找到这个档案。" };
      p.deleted_at = null;
      emitProfiles();
      return p;
    },
    reorder_profiles: (a) => {
      (a.ids as string[]).forEach((id, i) => {
        const p = s.profiles.find((x) => x.id === id);
        if (p) p.sort_order = i + 1;
      });
      emitProfiles();
      return null;
    },
    get_settings: () => ({ ...s.settings }),
    update_settings: (a) => {
      Object.assign(s.settings, a.patch as SettingsPatch);
      emit("yehan://settings", { ...s.settings });
      return { ...s.settings };
    },
    choose_game_dir: () => {
      s.install = { ...readyInstall(), source: "manual" };
      s.settings.game_dir = s.install.game_dir;
      if (s.login.phase === "idle" || s.login.phase === "failed") s.login = idleFor();
      push();
      emit("yehan://settings", { ...s.settings });
      return { ...s.install };
    },
    clear_game_dir: () => {
      s.settings.game_dir = null;
      s.install = readyInstall();
      push();
      return { ...s.install };
    },
    redetect_installation: () => {
      s.install = { ...s.install, checked_at: now() };
      push();
      return { ...s.install };
    },
    diagnostics: (): DiagnosticsReport => ({
      env: { app_version: "0.1.0", os: "Windows 10 Pro 22H2 (19045)", webview2: "131.0.2903.112", arch: "x86_64", scale_factor: window.devicePixelRatio },
      install: { ...s.install },
      network: s.network,
      health: s.health,
      profile_count: s.profiles.filter((p) => !p.deleted_at).length,
      providers_summary: s.providers.map((p) => [p.display_name, p.verification]),
      recent: [
        { at: "02:10:41.207", level: "INFO", target: "yehan::runtime", message: "bootstrap ok, profiles=4" },
        { at: "02:10:41.388", level: "INFO", target: "yehan_platform::install", message: "found game via install_record: D:\\Games\\<redacted>" },
        { at: "02:11:02.019", level: "WARN", target: "yehan_platform::net", message: "probe timeout after 3000 ms" },
      ],
    }),
    export_diagnostics: () => "C:\\Users\\玩家\\Desktop\\夜函-诊断-20261222.zip",
    open_folder: () => null,
    list_backups: () => [...s.backups].sort((a, b) => b.created_at - a.created_at),
    backup_now: () => {
      const b = { file_name: `yehan-${new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "")}.db`, created_at: now(), schema_version: 1, size_bytes: 28_900 };
      s.backups.push(b);
      return b;
    },
    restore_backup: () => ({ state: "healthy" }),
    install_update_package: () => ({ status: "cancelled" }),
    open_official_site: () => null,
    window_minimize: () => null,
    window_close: () => null,
    window_toggle_maximize: () => null,
    quit_app: () => null,
  };

  return {
    async invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
      const h = handlers[cmd];
      if (!h) throw { code: "unknown_command", message: `开发数据源不支持 ${cmd}` };
      try {
        return (await delay(h(args ?? {}))) as T;
      } catch (e) {
        await delay(null);
        throw e;
      }
    },
    async listen<T>(event: string, handler: (payload: T) => void) {
      if (!listeners.has(event)) listeners.set(event, new Set());
      const l = handler as Listener;
      listeners.get(event)!.add(l);
      return () => listeners.get(event)?.delete(l);
    },
  };
}
