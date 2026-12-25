// Hand-written mirror of crates/yehan-core/src/contract.rs.
// OWNER: lead. Keep in lock-step with the Rust contract (snake_case on the wire).

export type ProfileId = string;
export type RequestId = number;
export type Millis = number;

export type ServerMode = "official" | "channel";
export type RolePlatform = "android" | "ios";
export type ChannelId =
  | "bilibili"
  | "xiaomi"
  | "huawei"
  | "oppo"
  | "vivo"
  | "honor"
  | "m4399"
  | "qq"
  | "wechat"
  | "uc"
  | "qihoo"
  | "baidu"
  | "lenovo"
  | "guopan"
  | "ewan";

export type ProviderRef = { kind: "official" } | { kind: "channel"; channel: ChannelId };

export type ProviderCategory = "official_server" | "publisher" | "login_method";
export type LoginRoute = "client_account" | "channel_account" | "channel_scan";
export type CapabilityLevel = "direct" | "user_action" | "unverified" | "unavailable";
export type CapabilityKind =
  | "select_channel"
  | "open_auth"
  | "reuse_session"
  | "pick_account"
  | "reauth"
  | "confirm_result";

export interface Capability {
  kind: CapabilityKind;
  level: CapabilityLevel;
  evidence: string;
}

export type VerificationStatus =
  | "pending_review"
  | "planned"
  | "partial"
  | "implemented_unverified"
  | "verified"
  | "external_limit";

export type Applicability =
  | { state: "confirmed"; evidence: string }
  | { state: "unconfirmed"; note: string }
  | { state: "not_applicable"; reason: string };

/** NetEase ends this channel, or has ended it. Its characters can be moved to the official server. */
export interface Closing {
  /** From then on nobody can sign in with an account of the channel. */
  ends_at: Millis;
  /** The same day for people, e.g. 「2027 年 2 月 24 日」. */
  day: string;
  /** Where the player starts to move the character. */
  recover: string;
  /** What is not certain about it. */
  note: string | null;
}

export interface GuideStep {
  title: string;
  detail: string;
}

export interface ProviderInfo {
  id: string;
  provider: ProviderRef;
  display_name: string;
  aliases: string[];
  category: ProviderCategory;
  monogram: string;
  route: LoginRoute;
  capabilities: Capability[];
  verification: VerificationStatus;
  applicability: Applicability;
  closing: Closing | null;
  guide: GuideStep[];
  limitations: string[];
}

export type AvatarKind =
  | "moon"
  | "swallow"
  | "envelope"
  | "lantern"
  | "raven"
  | "key"
  | "candle"
  | "rose"
  | "compass"
  | "quill";

export interface Profile {
  id: ProfileId;
  remark: string;
  note: string | null;
  mode: ServerMode;
  channel: ChannelId | null;
  role_platform: RolePlatform | null;
  avatar: AvatarKind;
  /** The player's own picture (`data:image/webp;base64,…`), shown instead of `avatar`. */
  avatar_image: string | null;
  sort_order: number;
  created_at: Millis;
  updated_at: Millis;
  last_selected_at: Millis | null;
  last_confirmed_at: Millis | null;
  deleted_at: Millis | null;
}

export interface ProfileInput {
  remark: string;
  note: string | null;
  mode: ServerMode;
  channel: ChannelId | null;
  role_platform: RolePlatform | null;
  avatar: AvatarKind;
  /** `null` = no own picture; an earlier one is dropped. */
  avatar_image: string | null;
}

export interface Selection {
  mode: ServerMode;
  profile_id: ProfileId | null;
  channel: ChannelId | null;
}

export type CloseBehavior = "exit" | "tray";
/** The player's own picture on an account's card (WebP as a data: address). */
export interface ProfileCard {
  profile_id: ProfileId;
  image: string;
  /** Which part of a picture wider than the card is seen, in percent from the left. */
  position: number;
}

export type ThemePref = "dark" | "light" | "system";
export type MotionPref = "system" | "reduced" | "full";

export interface Settings {
  game_dir: string | null;
  close_behavior: CloseBehavior;
  tray_after_launch: boolean;
  theme: ThemePref;
  motion: MotionPref;
  observe_client_log: boolean;
  network_check: boolean;
  update_check: boolean;
  last_mode: ServerMode;
  last_official_profile: ProfileId | null;
  last_channel_profile: ProfileId | null;
  last_channel_guest: ChannelId | null;
  recent_channels: ChannelId[];
  first_run_done: boolean;
}

export interface SettingsPatch {
  close_behavior?: CloseBehavior;
  tray_after_launch?: boolean;
  theme?: ThemePref;
  motion?: MotionPref;
  observe_client_log?: boolean;
  network_check?: boolean;
  update_check?: boolean;
  first_run_done?: boolean;
}

export type InstallStatus = "checking" | "missing" | "invalid" | "ready" | "running";
export type InstallSource =
  | "manual"
  | "install_record"
  | "shortcut"
  | "common_path"
  | "running_process";
export type InstallIssue =
  | "dir_missing"
  | "exe_missing"
  | "not_a_file"
  | "unreadable"
  | "signature_invalid"
  | "signer_mismatch"
  | "not_game_folder";

export interface InstallationReport {
  status: InstallStatus;
  game_dir: string | null;
  exe_path: string | null;
  source: InstallSource | null;
  signature_ok: boolean;
  issues: InstallIssue[];
  checked_at: Millis;
}

export type ClientStage =
  | "unknown"
  | "booting"
  | "patching"
  | "login_page"
  | "signed_in"
  | "choose_platform"
  | "lobby"
  | "exiting";

/** One running game client. Owner fields are null when it was not started by 夜函. */
export interface GameClient {
  pid: number;
  since: Millis;
  stage: ClientStage;
  request_id: RequestId | null;
  provider: ProviderRef | null;
  profile_id: ProfileId | null;
}

export type NetworkState = "unknown" | "online" | "offline";

export type LoginPhase =
  | "idle"
  | "preparing"
  | "signing_in"
  | "starting_game"
  | "entering"
  | "in_game"
  | "signed_out"
  | "cancelled"
  | "failed";

export type FailureReason =
  | "game_not_found"
  | "install_invalid"
  | "network_unavailable"
  | "permission_declined"
  | "platform_running"
  | "sign_in_unavailable"
  | "channel_refused"
  | "launch_failed"
  | "not_accepted"
  | "exited_early"
  | "client_closed"
  | "still_entering"
  | "other_windows_account"
  | "internal";

export type UserAction =
  | "continue_login"
  | "pick_channel"
  | "choose_install"
  | "redetect"
  | "cancel"
  | "focus_client"
  | "show_steps"
  | "retry"
  | "relogin"
  | "switch_account"
  | "return_to_game"
  | "view_details";

export type Tone = "neutral" | "ok" | "busy" | "warn" | "error";

export interface LoginSnapshot {
  request_id: RequestId | null;
  phase: LoginPhase;
  provider: ProviderRef | null;
  profile_id: ProfileId | null;
  started_at: Millis | null;
  updated_at: Millis | null;
  failure: FailureReason | null;
  stalled: boolean;
  message: string;
  detail: string | null;
  primary: UserAction | null;
  actions: UserAction[];
}

export interface AppSnapshot {
  revision: number;
  selection: Selection;
  login: LoginSnapshot;
  /** The entries of all accounts, oldest first: every card shows its own. */
  logins: LoginSnapshot[];
  /** All running clients, oldest first. */
  games: GameClient[];
  install: InstallationReport;
  network: NetworkState;
  status_tone: Tone;
  status_text: string;
}

export type DataHealth =
  | { state: "healthy" }
  | { state: "migrated"; from_version: number; to_version: number; backup: string }
  | { state: "recovered_from_corrupt"; preserved: string }
  | { state: "newer_version"; found: number; supported: number };

export interface BackupInfo {
  file_name: string;
  created_at: Millis;
  schema_version: number;
  size_bytes: number;
}

export interface ExportResult {
  path: string;
  accounts: number;
}

/** `skipped`: already here. `unreadable`: damaged or only known to a newer 夜函. */
export interface ImportResult {
  added: number;
  skipped: number;
  unreadable: number;
}

export interface AppInfo {
  name: string;
  version: string;
  build: string;
  data_dir: string;
  log_dir: string;
}

export interface Bootstrap {
  app: AppInfo;
  health: DataHealth;
  settings: Settings;
  profiles: Profile[];
  providers: ProviderInfo[];
  snapshot: AppSnapshot;
  update: UpdateStatus;
}

/** A newer 夜函 on the release page. */
export interface ReleaseInfo {
  version: string;
  /** Plain text; empty when there is none. */
  notes: string;
  /** Of what will be downloaded. */
  size_bytes: number;
  package: UpdatePackage;
  /** `false`: only the page can be opened. */
  installable: boolean;
}

/** `patch`: only what has changed. `full_instead`: the installer, because the patch did not fit. */
export type UpdatePackage = "patch" | "full" | "full_instead";

export type UpdateStatus =
  | { state: "off" | "idle" | "checking" }
  | { state: "up_to_date"; checked_at: Millis }
  | { state: "available"; release: ReleaseInfo; problem: string | null }
  | { state: "downloading"; release: ReleaseInfo; done_bytes: number }
  | { state: "failed"; message: string };

export interface EnvInfo {
  app_version: string;
  os: string;
  webview2: string | null;
  arch: string;
  scale_factor: number | null;
}

export interface LogLine {
  at: string;
  level: string;
  target: string;
  message: string;
}

export interface DiagnosticsReport {
  env: EnvInfo;
  install: InstallationReport;
  network: NetworkState;
  health: DataHealth;
  profile_count: number;
  providers_summary: [string, VerificationStatus][];
  recent: LogLine[];
}

export interface CommandError {
  code: string;
  message: string;
}

/** UI-only effects returned by `perform_action` or pushed on `yehan://ui`. */
export type UiEffect =
  | { kind: "open_profile_picker" }
  | { kind: "open_channel_picker" }
  | { kind: "open_install_picker" }
  | { kind: "open_diagnostics" }
  | { kind: "show_steps"; provider_id: string }
  | { kind: "notice"; tone: Tone; text: string };

export interface ActionOutcome {
  snapshot: AppSnapshot;
  ui: UiEffect | null;
}

export type FolderKind = "data" | "logs" | "game" | "backups";

export interface UpdatePackageResult {
  /** "started": installer launched, app will exit; "cancelled": user closed the picker. */
  status: "started" | "cancelled";
}
