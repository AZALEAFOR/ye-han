// Sans-serif UI text helpers (not part of the serif font subset).
import type {
  Applicability,
  CapabilityKind,
  CapabilityLevel,
  ChannelId,
  ClientStage,
  Closing,
  InstallIssue,
  InstallSource,
  InstallStatus,
  Profile,
  ProviderInfo,
  RolePlatform,
  ServerMode,
  VerificationStatus,
} from "../bridge/types";

export const PLATFORM_LABEL: Record<RolePlatform, string> = { android: "安卓", ios: "iOS" };

export function channelName(providers: ProviderInfo[], channel: ChannelId | null): string {
  if (!channel) return "";
  const p = providers.find((x) => x.provider.kind === "channel" && x.provider.channel === channel);
  return p?.display_name ?? channel;
}

export function providerFor(providers: ProviderInfo[], mode: ServerMode, channel: ChannelId | null) {
  if (mode === "official") return providers.find((p) => p.provider.kind === "official") ?? null;
  if (!channel) return null;
  return providers.find((p) => p.provider.kind === "channel" && p.provider.channel === channel) ?? null;
}

/** What is known about the end of a channel; `over` once nobody can sign in there any more. */
export function closingOf(p: ProviderInfo | null | undefined): (Closing & { over: boolean }) | null {
  return p?.closing ? { ...p.closing, over: Date.now() >= p.closing.ends_at } : null;
}

/** The channels an account can still be added for. */
export function openProviders(providers: ProviderInfo[]): ProviderInfo[] {
  return providers.filter((p) => !closingOf(p)?.over);
}

/** 「网易官服 · 安卓」/「哔哩哔哩」/「小米 · 已停运」— always shown under the profile name. */
export function ownershipLine(profile: Pick<Profile, "mode" | "channel" | "role_platform">, providers: ProviderInfo[]): string {
  if (profile.mode === "official") {
    return profile.role_platform ? `网易官服 · ${PLATFORM_LABEL[profile.role_platform]}` : "网易官服";
  }
  const name = profile.channel ? channelName(providers, profile.channel) : "渠道未选择";
  const closing = closingOf(providerFor(providers, "channel", profile.channel));
  return [name, profile.role_platform && PLATFORM_LABEL[profile.role_platform], closing && (closing.over ? "已停运" : "即将停运")].filter(Boolean).join(" · ");
}

/** What a running client is doing, as far as its own log tells. */
export const CLIENT_STAGE: Record<ClientStage, string> = {
  unknown: "运行中",
  booting: "正在启动",
  patching: "正在更新资源",
  login_page: "在登录界面",
  signed_in: "已登录",
  choose_platform: "在选择角色平台",
  lobby: "已进入游戏",
  exiting: "正在关闭",
};

export const CAPABILITY_LEVEL_LABEL: Record<CapabilityLevel, string> = {
  direct: "直接支持",
  user_action: "需用户操作",
  unverified: "未验证",
  unavailable: "不可用",
};

export const CAPABILITY_KIND_LABEL: Record<CapabilityKind, string> = {
  select_channel: "选择渠道",
  open_auth: "打开登录窗口",
  reuse_session: "记住账号",
  pick_account: "选择账号",
  reauth: "失效后重新登录",
  confirm_result: "判断登录结果",
};

export const VERIFICATION_LABEL: Record<VerificationStatus, string> = {
  pending_review: "待核实",
  planned: "待实现",
  partial: "部分实现",
  implemented_unverified: "待实号验证",
  verified: "实号验证通过",
  external_limit: "外部限制",
};

/** Honest small tags shown in a provider's detail view. Empty for fully verified ones. */
export function providerTags(p: ProviderInfo): string[] {
  const tags: string[] = [];
  if (p.verification !== "verified") tags.push(VERIFICATION_LABEL[p.verification]);
  if (p.applicability.state === "unconfirmed") tags.push("适用性待核实");
  if (p.applicability.state === "not_applicable") tags.push("不适用");
  return tags;
}

export function applicabilityText(a: Applicability): string {
  switch (a.state) {
    case "confirmed":
      return a.evidence;
    case "unconfirmed":
      return a.note;
    case "not_applicable":
      return a.reason;
  }
}

export const ROUTE_LABEL = {
  client_account: "在网易的登录窗口里用手机号、邮箱或扫码登录",
  channel_account: "在渠道自己的登录页里登录一次，之后免登录；也可以改用手机扫码",
  channel_scan: "用手机上的游戏扫码登录，大约保存三天，到期后再扫一次",
} as const;

export const INSTALL_STATUS: Record<InstallStatus, { label: string; tone: "ok" | "busy" | "warn" | "error" }> = {
  checking: { label: "正在检测", tone: "busy" },
  missing: { label: "未找到游戏", tone: "error" },
  invalid: { label: "游戏文件不可用", tone: "error" },
  ready: { label: "已找到游戏", tone: "ok" },
  running: { label: "游戏运行中", tone: "ok" },
};

export const INSTALL_SOURCE: Record<InstallSource, string> = {
  manual: "手动选择",
  install_record: "安装记录",
  shortcut: "快捷方式",
  common_path: "常见位置",
  running_process: "正在运行的游戏",
};

export const INSTALL_ISSUE: Record<InstallIssue, string> = {
  dir_missing: "目录不存在",
  exe_missing: "目录中没有游戏程序",
  not_a_file: "游戏程序不是有效文件",
  unreadable: "无法读取游戏程序",
  signature_invalid: "游戏程序签名无效",
  signer_mismatch: "游戏程序的签名者不是网易",
  not_game_folder: "这不是第五人格的安装目录",
};

/** 20261223 */
export function formatDay(ms: number): string {
  return formatTime(ms).slice(0, 10).replaceAll("-", "");
}

export function formatTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** 「刚刚」/「12 分钟」/「3 小时 5 分」 */
export function formatRunning(since: number, now: number): string {
  const min = Math.floor((now - since) / 60_000);
  if (min < 1) return "刚刚启动";
  if (min < 60) return `已运行 ${min} 分钟`;
  const m = min % 60;
  return `已运行 ${Math.floor(min / 60)} 小时${m ? ` ${m} 分` : ""}`;
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
