// Sans-serif UI text helpers (not part of the serif font subset).
import type {
  Applicability,
  CapabilityKind,
  CapabilityLevel,
  ChannelId,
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

/** 「网易官服 · 安卓」/「哔哩哔哩」— always shown under the profile name. */
export function ownershipLine(profile: Pick<Profile, "mode" | "channel" | "role_platform">, providers: ProviderInfo[]): string {
  if (profile.mode === "official") {
    return profile.role_platform ? `网易官服 · ${PLATFORM_LABEL[profile.role_platform]}` : "网易官服";
  }
  const name = profile.channel ? channelName(providers, profile.channel) : "渠道未选择";
  return profile.role_platform ? `${name} · ${PLATFORM_LABEL[profile.role_platform]}` : name;
}

export const CAPABILITY_LEVEL_LABEL: Record<CapabilityLevel, string> = {
  direct: "直接支持",
  user_action: "需用户操作",
  unverified: "未验证",
  unavailable: "不可用",
};

export const CAPABILITY_KIND_LABEL: Record<CapabilityKind, string> = {
  select_channel: "选择渠道",
  open_auth: "打开登录界面",
  reuse_session: "沿用客户端登录状态",
  pick_account: "选择账号",
  reauth: "失效后重新登录",
  confirm_result: "确认登录结果",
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
  client_account: "在电脑客户端内用账号登录",
  mobile_scan: "电脑客户端显示二维码，用手机扫码确认",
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

export function formatTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
