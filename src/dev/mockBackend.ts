// Development-only in-memory backend. Reachable ONLY through the `import.meta.env.DEV`
// branch in src/bridge/api.ts — production bundles never contain this module.
// Scenario: `?scenario=` empty | single | multi | same-name-cross-channel | long-name |
// not-installed | install-invalid | checking | game-running | offline | waiting | stalled |
// cancelled | game-closed | still-entering | other-windows-account | sign-in-again |
// signed-out | in-game | two-games | channel-open.  Extra: `&health=newer|corrupt|migrated`,
// `&update=available|full|instead|problem|page-only|downloading|failed|off`.
import type { Backend } from "../bridge/api";
import type {
  ActionOutcome,
  AppSnapshot,
  AvatarKind,
  BackupInfo,
  Bootstrap,
  ChannelId,
  ClientStage,
  DataHealth,
  DiagnosticsReport,
  FailureReason,
  GameClient,
  InstallationReport,
  LoginSnapshot,
  Profile,
  ProfileInput,
  ProviderInfo,
  ProviderRef,
  ReleaseInfo,
  Selection,
  Settings,
  SettingsPatch,
  UiEffect,
  UpdateStatus,
  UserAction,
} from "../bridge/types";
// Written by crates/yehan-core/tests/providers.rs from the real catalog.
import catalog from "./providers.json";

export const MOCK_MARKER = "YEHAN_DEV_MOCK_BACKEND";

const RELEASE: ReleaseInfo = {
  version: "0.2.0",
  notes: "渠道账号登录后可以选择小号。\n修复减少动画时主视觉不显示的问题。\n安装前请先退出游戏里的登录窗口。",
  size_bytes: 1_178_393,
  package: "patch",
  installable: true,
};
const WHOLE: ReleaseInfo = { ...RELEASE, size_bytes: 12_398_231, package: "full" };

type Listener = (payload: unknown) => void;

export const mockProviders = () => catalog as unknown as ProviderInfo[];

const now = () => Date.now();

function mkProfile(id: string, remark: string, mode: Profile["mode"], channel: ChannelId | null, platform: Profile["role_platform"], avatar: AvatarKind, order: number, note: string | null = null): Profile {
  const t = now() - (10 - order) * 86_400_000;
  return { id, remark, note, mode, channel, role_platform: platform, avatar, avatar_image: null, sort_order: order, created_at: t, updated_at: t, last_selected_at: null, last_confirmed_at: null, deleted_at: null };
}

function defaultSettings(): Settings {
  return {
    game_dir: null,
    close_behavior: "exit",
    tray_after_launch: false,
    theme: "dark",
    motion: "system",
    observe_client_log: true,
    network_check: true,
    update_check: true,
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
  return { request_id: null, phase: "idle", provider: null, profile_id: null, started_at: null, updated_at: null, failure: null, stalled: false, message: "", detail: null, primary: null, actions: [] };
}

class MockState {
  revision = 1;
  profiles: Profile[] = [];
  cards = new Map<string, { image: string; position: number }>();
  settings = defaultSettings();
  install = readyInstall();
  network: AppSnapshot["network"] = "online";
  /** Entries by account slot, running clients by age — like the state machine in Rust. */
  entries = new Map<string, LoginSnapshot>();
  games: GameClient[] = [];
  selection: Selection = { mode: "official", profile_id: null, channel: null };
  health: DataHealth = { state: "healthy" };
  update: UpdateStatus = { state: "up_to_date", checked_at: now() };
  updateAnswer: UpdateStatus = { state: "up_to_date", checked_at: now() };
  updateStop = false;
  nextRequest = 1;
  pendingUi: UiEffect | null = null;
  backups: BackupInfo[] = [
    { file_name: "yehan-20261220-2130.db", created_at: now() - 2 * 86_400_000, schema_version: 1, size_bytes: 24_576 },
    { file_name: "yehan-20261221-0915.db", created_at: now() - 86_400_000, schema_version: 1, size_bytes: 28_672 },
  ];
  providers = mockProviders();
}

/** A stand-in for a picture of the player's own: a sun over hills, `at` parts of the width from the left. */
function drawn(width: number, height: number, hue: number, at: number): string {
  const c = document.createElement("canvas");
  Object.assign(c, { width, height });
  const g = c.getContext("2d");
  if (!g) return "";
  const sky = g.createLinearGradient(0, 0, 0, height);
  sky.addColorStop(0, `hsl(${hue} 45% 34%)`);
  sky.addColorStop(1, `hsl(${hue + 50} 70% 72%)`);
  g.fillStyle = sky;
  g.fillRect(0, 0, width, height);
  g.fillStyle = `hsl(${hue + 60} 90% 88%)`;
  g.beginPath();
  g.arc(width * at, height * 0.42, height * 0.17, 0, 7);
  g.fill();
  [0.62, 0.76].forEach((y, i) => {
    g.fillStyle = `hsl(${hue} 34% ${30 - i * 12}%)`;
    g.beginPath();
    g.moveTo(0, height);
    for (let x = 0; x <= width; x += 8) g.lineTo(x, height * (y + 0.06 * Math.sin(x / (height * (0.5 - i * 0.14)) + i)));
    g.lineTo(width, height);
    g.fill();
  });
  return c.toDataURL("image/webp", 0.9);
}

export function createMockBackend(): Backend {
  console.info(`[${MOCK_MARKER}] 夜函界面预览使用开发数据源`);
  const params = new URLSearchParams(window.location.search);
  const scenario = params.get("scenario") ?? "multi";
  const s = new MockState();
  const theme = params.get("theme");
  if (theme === "light" || theme === "system") s.settings.theme = theme;
  const listeners = new Map<string, Set<Listener>>();

  const emit = (event: string, payload: unknown) => listeners.get(event)?.forEach((l) => l(payload));
  const setUpdate = (u: UpdateStatus) => {
    s.update = u;
    emit("yehan://update", u);
  };
  const providerRef = (): ProviderRef | null =>
    s.selection.mode === "official" ? { kind: "official" } : s.selection.channel ? { kind: "channel", channel: s.selection.channel } : null;
  const providerInfo = () => {
    const ref = providerRef();
    if (!ref) return null;
    return s.providers.find((p) => JSON.stringify(p.provider) === JSON.stringify(ref)) ?? null;
  };

  const slotOf = (sel: Selection) => sel.profile_id ?? `guest:${sel.mode === "official" ? "official" : sel.channel}`;

  function idleFor(): LoginSnapshot {
    const base = idleLogin();
    if (s.install.status === "checking") return base;
    if (s.install.status === "missing" || s.install.status === "invalid")
      return { ...base, message: "没有找到第五人格，请选择安装位置。", primary: "choose_install", actions: ["redetect"] };
    if (s.selection.mode === "channel" && !s.selection.channel) return { ...base, primary: "pick_channel" };
    return { ...base, primary: "continue_login" };
  }

  const current = (): LoginSnapshot => s.entries.get(slotOf(s.selection)) ?? idleFor();
  const clientOf = (l: LoginSnapshot) => s.games.find((g) => l.request_id !== null && g.request_id === l.request_id);

  function statusOf(l: LoginSnapshot): Pick<AppSnapshot, "status_tone" | "status_text"> {
    if (l.phase === "failed") {
      const failed: Partial<Record<FailureReason, string>> = {
        network_unavailable: "网络不可用",
        still_entering: "上一个游戏还在登录",
        other_windows_account: "没有得到权限",
      };
      return { status_tone: "warn", status_text: (l.failure && failed[l.failure]) ?? "登录没有完成" };
    }
    if (l.phase === "signed_out") return { status_tone: "warn", status_text: "游戏在等待登录" };
    if (l.phase === "starting_game" && l.stalled) return { status_tone: "warn", status_text: "游戏已关闭" };
    if (l.phase === "entering" && l.primary) return { status_tone: "warn", status_text: "等你在游戏里点登录" };
    const words: Partial<Record<LoginSnapshot["phase"], string>> = {
      preparing: "正在打开登录窗口",
      signing_in: "等待你登录",
      starting_game: "正在启动游戏",
      entering: "正在登录游戏",
    };
    const word = words[l.phase];
    if (word) return { status_tone: l.stalled ? "warn" : "busy", status_text: l.stalled ? "没有看到登录窗口" : word };
    if (s.games.length) return { status_tone: "ok", status_text: s.games.length === 1 ? "游戏运行中" : `${s.games.length} 个游戏运行中` };
    if (s.install.status === "checking") return { status_tone: "busy", status_text: "正在检测游戏…" };
    if (s.install.status === "missing") return { status_tone: "warn", status_text: "没有找到游戏" };
    if (s.install.status === "invalid") return { status_tone: "error", status_text: "游戏文件校验未通过" };
    if (s.network === "offline") return { status_tone: "warn", status_text: "网络不可用" };
    return { status_tone: "ok", status_text: "已找到游戏" };
  }

  const installNow = (): InstallationReport => ({ ...s.install, status: s.install.status === "ready" && s.games.length ? "running" : s.install.status });

  function snapshot(): AppSnapshot {
    const login = current();
    return {
      revision: s.revision,
      selection: { ...s.selection },
      login: { ...login, actions: [...login.actions] },
      logins: [...s.entries.values()].sort((a, b) => a.request_id! - b.request_id!).map((l) => ({ ...l, actions: [...l.actions] })),
      games: s.games.map((g) => ({ ...g })),
      install: installNow(),
      network: s.network,
      ...statusOf(login),
    };
  }

  function push() {
    s.revision += 1;
    emit("yehan://state", snapshot());
    return snapshot();
  }

  /** Views of an entry, worded like `LoginFlow::entry_snapshot`. */
  const signingIn = (ref: ProviderRef | null): Partial<LoginSnapshot> => {
    const info = s.providers.find((p) => JSON.stringify(p.provider) === JSON.stringify(ref));
    return {
      phase: "signing_in",
      message: "请在登录窗口完成登录。",
      detail: info?.route === "channel_scan" ? `用${info.display_name}版第五人格手机客户端扫描二维码，登录大约保存三天。` : ref?.kind === "channel" ? `在窗口里登录你的${info?.display_name ?? "渠道"}账号，下次不用再输入。` : "可用手机号、邮箱或扫码。勾选「记住账号」后，下次不用再输入。",
      primary: "focus_client",
      actions: ["show_steps", "cancel"],
    };
  };
  const starting: Partial<LoginSnapshot> = { phase: "starting_game", message: "正在启动第五人格…", detail: null, primary: null, actions: [] };
  const entering: Partial<LoginSnapshot> = { phase: "entering", message: "正在登录游戏…", detail: null, primary: null, actions: [] };
  const cancelled: Partial<LoginSnapshot> = { phase: "cancelled", message: "已取消登录。", detail: null, primary: "continue_login", actions: ["cancel"], stalled: false };
  const failed = (failure: FailureReason, message: string, detail: string | null = null): Partial<LoginSnapshot> => ({
    phase: "failed",
    failure,
    message,
    detail,
    primary: "retry",
    actions: ["view_details", "cancel"],
  });
  const offline = failed("network_unavailable", "暂时连不上服务，已保留你的选择。");
  const inGame = (stage: ClientStage): Partial<LoginSnapshot> => ({
    phase: "in_game",
    message: stage === "choose_platform" ? "已登录，请在游戏里选择角色平台。" : "已进入游戏。",
    detail: null,
    primary: "return_to_game",
    actions: ["switch_account"],
  });

  function open(sel: Selection, view: Partial<LoginSnapshot>, stage: ClientStage | null, age: number): LoginSnapshot {
    const provider: ProviderRef = sel.mode === "official" ? { kind: "official" } : { kind: "channel", channel: sel.channel! };
    const entry: LoginSnapshot = { ...idleLogin(), request_id: s.nextRequest++, provider, profile_id: sel.profile_id, started_at: now() - age, updated_at: now(), ...view };
    s.entries.set(slotOf(sel), entry);
    if (stage) s.games.push({ pid: 18_244 + s.games.length * 612, since: now() - age, stage, request_id: entry.request_id, provider, profile_id: sel.profile_id });
    return entry;
  }

  function begin(): AppSnapshot {
    const l = current();
    if (clientOf(l) || ["preparing", "signing_in", "starting_game"].includes(l.phase)) return snapshot();
    const sel = { ...s.selection };
    const entry = open(sel, { phase: "preparing", message: "正在打开登录窗口…", actions: ["cancel"] }, null, 0);
    if (sel.channel && !s.settings.recent_channels.includes(sel.channel)) {
      s.settings.recent_channels = [sel.channel, ...s.settings.recent_channels].slice(0, 6);
      emit("yehan://settings", { ...s.settings });
    }
    const step = (ms: number, next: () => Partial<LoginSnapshot>) =>
      window.setTimeout(() => {
        if (s.entries.get(slotOf(sel)) !== entry || entry.phase === "cancelled" || entry.phase === "failed") return;
        Object.assign(entry, next(), { updated_at: now() });
        push();
      }, ms);
    step(700, () =>
      s.network === "offline"
        ? offline
        : signingIn(entry.provider),
    );
    step(5200, () => {
      s.games.push({ pid: 18_244 + s.games.length * 612, since: now(), stage: "booting", request_id: entry.request_id, provider: entry.provider, profile_id: sel.profile_id });
      return starting;
    });
    step(7200, () => entering);
    step(8600, () => {
      const g = clientOf(entry);
      if (g) g.stage = "choose_platform";
      return inGame("choose_platform");
    });
    return push();
  }

  function deriveSelectionChange(sel: Selection) {
    if (slotOf(sel) === slotOf(s.selection)) return;
    if (["failed", "cancelled"].includes(current().phase)) s.entries.delete(slotOf(s.selection));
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
  }

  function perform(action: UserAction, rid: number | null): ActionOutcome {
    // With an id the action belongs to that entry, whichever account is selected.
    const l = rid === null ? current() : [...s.entries.values()].find((e) => e.request_id === rid);
    if (!l) return { snapshot: snapshot(), ui: null };
    const slot = [...s.entries].find(([, e]) => e === l)?.[0];
    let ui: UiEffect | null = null;
    switch (action) {
      case "continue_login":
      case "retry":
        return { snapshot: begin(), ui: null };
      case "cancel":
        if (["preparing", "signing_in", "starting_game"].includes(l.phase) && !clientOf(l))
          Object.assign(l, cancelled);
        else if (!clientOf(l) && slot) s.entries.delete(slot);
        break;
      case "relogin":
        Object.assign(l, signingIn(l.provider), { actions: ["return_to_game", "show_steps"] });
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
        break;
      default:
        break; // focus_client / return_to_game: window focus only
    }
    return { snapshot: push(), ui };
  }

  function emitProfiles() {
    // Copies, like everything that comes from Rust.
    emit("yehan://profiles", s.profiles.filter((p) => !p.deleted_at).sort((a, b) => a.sort_order - b.sort_order).map((p) => ({ ...p })));
  }

  function validate(input: ProfileInput) {
    if (!input.remark.trim()) throw { code: "invalid_input", message: "名字不能为空。" };
    if (input.mode === "channel" && !input.channel) throw { code: "invalid_input", message: "渠道服账号必须选择渠道。" };
  }

  // ---------- scenarios ----------
  const P = {
    wanfeng: mkProfile("p-wanfeng", "晚枫", "official", null, "android", "moon", 1, "主号，常玩监管者"),
    wudao: mkProfile("p-wudao", "雾岛", "official", null, "ios", "swallow", 2),
    laixin: mkProfile("p-laixin", "来信", "channel", "bilibili", null, "envelope", 3),
    changye: mkProfile("p-changye", "长夜", "channel", "huawei", "android", "lantern", 4),
  };
  const multi = () => {
    s.profiles = [P.wanfeng, P.wudao, P.laixin, P.changye];
    s.settings.recent_channels = ["bilibili", "huawei", "oppo", "vivo", "honor", "m4399"];
    s.selection = { mode: "official", profile_id: "p-wanfeng", channel: null };
    s.settings.last_official_profile = "p-wanfeng";
    s.settings.last_channel_profile = "p-laixin";
  };
  const wanfeng: Selection = { mode: "official", profile_id: "p-wanfeng", channel: null };
  const laixin: Selection = { mode: "channel", profile_id: "p-laixin", channel: "bilibili" };
  switch (scenario) {
    case "empty":
      s.settings.first_run_done = false;
      break;
    // Own pictures in the sizes of 0.1.5 (a wide strip) and of today, with and without an avatar.
    case "pictures":
      multi();
      s.cards.set("p-wudao", { image: drawn(1356, 384, 330, 0.12), position: 50 });
      s.cards.set("p-laixin", { image: drawn(1280, 800, 200, 0.7), position: 50 });
      P.wudao.avatar_image = drawn(256, 256, 20, 0.5);
      P.changye.avatar_image = drawn(256, 256, 150, 0.4);
      break;
    case "many": {
      multi();
      const kinds: Profile["avatar"][] = ["key", "candle", "rose", "compass", "quill", "raven", "moon", "swallow"];
      const names = ["旧钥匙", "烛下", "玫瑰园", "南归", "未寄出的信", "渡鸦", "巡夜人", "燕尾"];
      s.profiles = [...s.profiles, ...names.map((n, i) => mkProfile(`p-more-${i}`, n, i % 3 ? "official" : "channel", i % 3 ? null : "huawei", i % 2 ? "ios" : "android", kinds[i], 5 + i))];
      break;
    }
    // One channel has ended, one is about to.
    case "closing":
      multi();
      s.profiles = [P.wanfeng, mkProfile("p-chuandeng", "传灯", "channel", "xiaomi", "android", "candle", 2), mkProfile("p-yeyu", "夜雨", "channel", "guopan", null, "rose", 3)];
      s.settings.recent_channels = ["xiaomi", "guopan"];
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
    case "install-invalid":
      multi();
      s.install = { ...readyInstall(), status: "invalid", signature_ok: false, issues: ["signature_invalid"] };
      break;
    case "checking":
      multi();
      s.install = { ...readyInstall(), status: "checking", game_dir: null, exe_path: null, source: null };
      window.setTimeout(() => {
        if (params.get("settle") !== "1") return;
        s.install = readyInstall();
        push();
      }, 1800);
      break;
    case "game-running":
      multi();
      s.games.push({ pid: 18_244, since: now() - 600_000, stage: "lobby", request_id: null, provider: null, profile_id: null });
      break;
    case "offline":
      multi();
      s.network = "offline";
      open(wanfeng, offline, null, 0);
      break;
    case "waiting":
      multi();
      open(wanfeng, signingIn({ kind: "official" }), null, 40_000);
      break;
    case "stalled":
      multi();
      open(wanfeng, { phase: "preparing", stalled: true, message: "没有看到登录窗口？", detail: "如果 Windows 正在询问是否允许更改，请选择「是」；提示可能在任务栏闪烁。", actions: ["view_details", "cancel"] }, null, 40_000);
      break;
    case "cancelled":
      multi();
      open(wanfeng, cancelled, null, 0);
      break;
    case "game-closed":
      multi();
      open(wanfeng, { phase: "starting_game", stalled: true, message: "游戏关闭了。", detail: "如果它在更新，会很快自己重新打开。", actions: ["cancel"] }, null, 40_000);
      break;
    case "still-entering":
      multi();
      open(wanfeng, failed("still_entering", "上一个游戏还没登录完。", "等它进入游戏后再试；也可以先关掉那个游戏。"), null, 0);
      break;
    case "other-windows-account":
      multi();
      s.selection = laixin;
      open(laixin, failed("other_windows_account", "渠道登录需要你自己的管理员权限。", "刚才授权的是另一个 Windows 账户，它打不开你的登录资料。"), null, 0);
      break;
    case "sign-in-again":
      multi();
      open(wanfeng, { phase: "entering", message: "已登录。", detail: "请回到游戏，再点一次登录。", primary: "return_to_game" }, "login_page", 40_000);
      break;
    case "signed-out":
      multi();
      open(wanfeng, { phase: "signed_out", message: "游戏在等待登录。", detail: "可以重新登录，或换一个账号。", primary: "relogin", actions: ["return_to_game"] }, "login_page", 3_900_000);
      break;
    case "in-game":
      multi();
      open(wanfeng, inGame("lobby"), "lobby", 600_000);
      break;
    case "two-games":
      multi();
      open(wanfeng, inGame("lobby"), "lobby", 3_900_000);
      open(laixin, inGame("choose_platform"), "choose_platform", 40_000);
      s.selection = { mode: "official", profile_id: "p-wudao", channel: null };
      break;
    case "channel-open":
      multi();
      s.settings.recent_channels = ["bilibili", "huawei", "oppo", "vivo", "honor", "m4399"];
      s.settings.last_channel_profile = null;
      s.selection = { mode: "channel", profile_id: null, channel: null };
      s.settings.last_mode = "channel";
      s.pendingUi = { kind: "open_channel_picker" };
      break;
    case "multi":
    default:
      multi();
  }
  const update = params.get("update");
  if (update === "available") s.update = s.updateAnswer = { state: "available", release: RELEASE, problem: null };
  if (update === "full") s.update = s.updateAnswer = { state: "available", release: WHOLE, problem: null };
  if (update === "instead") s.update = { state: "downloading", release: { ...WHOLE, package: "full_instead" }, done_bytes: 5_100_000 };
  if (update === "problem") s.update = { state: "available", release: WHOLE, problem: "下载没有完成。可以重试，或打开发布页自己下载。" };
  if (update === "page-only") s.update = { state: "available", release: { ...WHOLE, size_bytes: 0, installable: false }, problem: null };
  if (update === "downloading") s.update = { state: "downloading", release: WHOLE, done_bytes: 5_100_000 };
  if (update === "failed") s.update = s.updateAnswer = { state: "failed", message: "连不上发布页，没有查到新版本。可以稍后再试，或自己打开发布页看看。" };
  if (update === "off") s.update = { state: "off" };
  const health = params.get("health");
  if (health === "newer") s.health = { state: "newer_version", found: 4, supported: 2 };
  if (health === "corrupt") s.health = { state: "recovered_from_corrupt", preserved: "yehan.corrupt-20261222-0210.db" };
  if (health === "migrated") s.health = { state: "migrated", from_version: 1, to_version: 2, backup: "yehan-before-v2.db" };

  const delay = <T,>(v: T, ms = 120) => new Promise<T>((r) => window.setTimeout(() => r(v), ms));

  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    bootstrap: (): Bootstrap => ({
      app: { name: "夜函", version: "0.1.0", build: "dev", data_dir: "C:\\Users\\玩家\\AppData\\Roaming\\com.yehan.launcher", log_dir: "C:\\Users\\玩家\\AppData\\Roaming\\com.yehan.launcher\\logs" },
      health: s.health,
      settings: { ...s.settings },
      profiles: s.profiles.filter((p) => !p.deleted_at),
      providers: s.providers,
      snapshot: snapshot(),
      update: s.update,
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
    sign_in: (a) => {
      deriveSelectionChange(a.selection as Selection);
      emit("yehan://settings", { ...s.settings });
      const l = current();
      if (l.phase === "signed_out") Object.assign(l, signingIn(l.provider), { actions: ["return_to_game", "show_steps"] });
      return clientOf(l) ? push() : begin();
    },
    cancel_login: (a) => perform("cancel", a.request_id as number).snapshot,
    perform_action: (a) => perform(a.action as UserAction, (a.request_id as number | null) ?? null),
    focus_client: () => null,
    forget_account: (a) => {
      const id = (a.profile_id as string | null) ?? null;
      if (s.games.some((g) => g.profile_id === id && g.request_id !== null)) throw { code: "in_use", message: "这个账号正在使用，请先关闭它的游戏和登录窗口。" };
      return null;
    },
    list_profiles: () => s.profiles.filter((p) => !p.deleted_at),
    list_removed_profiles: () =>
      s.profiles
        .filter((p) => p.deleted_at && !s.profiles.some((x) => (!x.deleted_at || x.deleted_at > p.deleted_at!) && x.mode === p.mode && x.channel === p.channel && x.remark === p.remark))
        .sort((a, b) => (b.deleted_at ?? 0) - (a.deleted_at ?? 0)),
    create_profile: (a) => {
      const input = a.input as ProfileInput;
      validate(input);
      const p: Profile = { ...mkProfile(`p-${now().toString(36)}`, input.remark.trim(), input.mode, input.channel, input.role_platform, input.avatar, s.profiles.length + 1, input.note), avatar_image: input.avatar_image };
      s.profiles.push(p);
      emitProfiles();
      return p;
    },
    profile_cards: () => s.profiles.filter((p) => !p.deleted_at && s.cards.has(p.id)).map((p) => ({ profile_id: p.id, ...s.cards.get(p.id)! })),
    set_profile_card: (a) => {
      if (a.image) s.cards.set(a.id as string, { image: a.image as string, position: 50 });
      else s.cards.delete(a.id as string);
    },
    set_card_position: (a) => {
      s.cards.get(a.id as string)!.position = a.position as number;
    },
    update_profile: (a) => {
      const input = a.input as ProfileInput;
      validate(input);
      const p = s.profiles.find((x) => x.id === a.id);
      if (!p) throw { code: "not_found", message: "找不到该账号，它可能已被移除。" };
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
      if (!p) throw { code: "not_found", message: "找不到该账号，它可能已被移除。" };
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
      if (!p) throw { code: "not_found", message: "找不到该账号，它可能已被移除。" };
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
      push();
      emit("yehan://settings", { ...s.settings });
      return installNow();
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
    export_accounts: (a) => ({ path: `C:\\Users\\玩家\\Desktop\\${a.name as string}.yehan`, accounts: s.profiles.filter((p) => !p.deleted_at).length }),
    import_accounts: () => {
      const add = [mkProfile("p-import-a", "旧电脑大号", "official", null, "android", "compass", 8), mkProfile("p-import-b", "旧电脑小号", "channel", "huawei", null, "raven", 9)];
      const fresh = add.filter((a) => !s.profiles.some((p) => p.id === a.id));
      s.profiles.push(...fresh);
      emitProfiles();
      return { added: fresh.length, skipped: 4 + add.length - fresh.length, unreadable: 0 };
    },
    install_update_package: () => ({ status: "cancelled" }),
    check_update: () => {
      setUpdate({ state: "checking" });
      window.setTimeout(() => setUpdate(s.updateAnswer), 500);
      return null;
    },
    start_update: () => {
      let done = 0;
      s.updateStop = false;
      const release = s.update.state === "available" ? s.update.release : RELEASE;
      const step = () => {
        if (s.updateStop) return setUpdate({ state: "available", release, problem: null });
        done = Math.min(release.size_bytes, done + release.size_bytes / 20);
        setUpdate({ state: "downloading", release, done_bytes: done });
        if (done < release.size_bytes) window.setTimeout(step, 200);
      };
      step();
      return null;
    },
    cancel_update: () => {
      s.updateStop = true;
      return null;
    },
    open_release_page: () => null,
    open_official_site: () => null,
    open_closing_page: () => null,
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
