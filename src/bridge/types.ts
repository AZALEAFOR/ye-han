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
  | "guopan";

export type ProviderRef = { kind: "official" } | { kind: "channel"; channel: ChannelId };

export type ProviderCategory = "official_server" | "publisher" | "login_method";
export type LoginRoute = "client_account" | "mobile_scan";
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
}

export interface Selection {
  mode: ServerMode;
  profile_id: ProfileId | null;
  channel: ChannelId | null;
}

export type LaunchMode = "auto" | "platform" | "direct";
export type CloseBehavior = "exit" | "tray";
export type MotionPref = "system" | "reduced" | "full";

export interface Settings {
  game_dir: string | null;
  launch_mode: LaunchMode;
  close_behavior: CloseBehavior;
  tray_after_launch: boolean;
  motion: MotionPref;
  observe_client_log: boolean;
  network_check: boolean;
  last_mode: ServerMode;
  last_official_profile: ProfileId | null;
  last_channel_profile: ProfileId | null;
  last_channel_guest: ChannelId | null;
  recent_channels: ChannelId[];
  first_run_done: boolean;
}

export interface SettingsPatch {
  launch_mode?: LaunchMode;
  close_behavior?: CloseBehavior;
  tray_after_launch?: boolean;
  motion?: MotionPref;
  observe_client_log?: boolean;
  network_check?: boolean;
  first_run_done?: boolean;
}

export type InstallStatus = "checking" | "missing" | "invalid" | "ready" | "running";
export type InstallSource =
  | "manual"
  | "platform_record"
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
export type PlatformStatus = "missing" | "ready" | "invalid";

export interface PlatformReport {
  status: PlatformStatus;
  launcher_path: string | null;
  protocol_registered: boolean;
  game_id: number;
}

export interface InstallationReport {
  status: InstallStatus;
  game_dir: string | null;
  exe_path: string | null;
  source: InstallSource | null;
  signature_ok: boolean;
  issues: InstallIssue[];
  platform: PlatformReport;
  checked_at: Millis;
}

export type GameRunState = "not_running" | "starting" | "running" | "exited_early";
export type ClientStage = "unknown" | "booting" | "patching" | "sdk_ready" | "exiting";

export interface GameSnapshot {
  run: GameRunState;
  pid: number | null;
  since: Millis | null;
  stage: ClientStage;
  window_found: boolean;
}

export type NetworkState = "unknown" | "online" | "offline";

export type LoginPhase =
  | "idle"
  | "preparing"
  | "opening_platform"
  | "starting_game"
  | "awaiting_client"
  | "confirmed"
  | "expired"
  | "cancelled"
  | "failed"
  | "game_busy";

export type FailureReason =
  | "game_not_found"
  | "install_invalid"
  | "platform_missing"
  | "launch_failed"
  | "exited_early"
  | "network_unavailable"
  | "client_closed"
  | "internal";

export type ResultSource = "none" | "user" | "client_log";

export type UserAction =
  | "continue_login"
  | "pick_channel"
  | "choose_install"
  | "redetect"
  | "cancel"
  | "focus_client"
  | "focus_platform"
  | "show_steps"
  | "confirm_in_game"
  | "report_expired"
  | "relogin"
  | "retry"
  | "switch_account"
  | "launch_game"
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
  source: ResultSource;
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
  game: GameSnapshot;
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
}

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
  | { kind: "show_steps"; provider_id: string };

export interface ActionOutcome {
  snapshot: AppSnapshot;
  ui: UiEffect | null;
}

export type FolderKind = "data" | "logs" | "game" | "backups";

export interface UpdatePackageResult {
  /** "started": installer launched, app will exit; "cancelled": user closed the picker. */
  status: "started" | "cancelled";
}
