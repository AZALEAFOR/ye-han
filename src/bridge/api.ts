// Typed bridge to the Rust command layer. OWNER: lead.
// In the Tauri app this calls `invoke`. In a plain browser dev session (no Tauri)
// it falls back to the development mock in `src/dev/mockBackend.ts`, which is
// only reachable when `import.meta.env.DEV` is true — production builds never
// contain the mock.

import type {
  ActionOutcome,
  AppSnapshot,
  BackupInfo,
  Bootstrap,
  ChannelId,
  CommandError,
  DiagnosticsReport,
  ExportResult,
  FolderKind,
  ImportResult,
  InstallationReport,
  Profile,
  ProfileCard,
  ProfileId,
  ProfileInput,
  RequestId,
  Selection,
  Settings,
  SettingsPatch,
  UiEffect,
  UpdatePackageResult,
  UpdateStatus,
  UserAction,
  DataHealth,
} from "./types";

export interface Backend {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<() => void>;
}

function hasTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

let backendPromise: Promise<Backend> | null = null;

async function loadBackend(): Promise<Backend> {
  if (hasTauri()) {
    const core = await import("@tauri-apps/api/core");
    const ev = await import("@tauri-apps/api/event");
    return {
      invoke: <T,>(cmd: string, args?: Record<string, unknown>) => core.invoke<T>(cmd, args),
      listen: async <T,>(event: string, handler: (payload: T) => void) => {
        const un = await ev.listen<T>(event, (e) => handler(e.payload));
        return un;
      },
    };
  }
  if (import.meta.env.DEV) {
    const mock = await import("../dev/mockBackend");
    return mock.createMockBackend();
  }
  throw toCommandError({ code: "no_backend", message: "界面未在夜函应用中运行。" });
}

export function backend(): Promise<Backend> {
  if (!backendPromise) backendPromise = loadBackend();
  return backendPromise;
}

export function toCommandError(e: unknown): CommandError {
  if (e && typeof e === "object" && "code" in e && "message" in e) {
    return e as CommandError;
  }
  if (typeof e === "string") return { code: "error", message: e };
  return { code: "error", message: "操作没有完成，请重试。" };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const b = await backend();
  try {
    return await b.invoke<T>(cmd, args);
  } catch (e) {
    throw toCommandError(e);
  }
}

export const EVENTS = {
  state: "yehan://state",
  ui: "yehan://ui",
  profiles: "yehan://profiles",
  settings: "yehan://settings",
  visibility: "yehan://visibility",
  update: "yehan://update",
} as const;

export const api = {
  bootstrap: () => call<Bootstrap>("bootstrap"),
  snapshot: () => call<AppSnapshot>("get_snapshot"),
  /** Window painted: lets Rust show the (initially hidden) window. A new version that does not
   *  work is replaced by the old one again. */
  uiReady: (works: boolean) => call<void>("ui_ready", { works }),

  // selection & login
  select: (selection: Selection) => call<AppSnapshot>("select", { selection }),
  /** Choose an account and sign it in, in one step. One that is playing comes to the front. */
  signIn: (selection: Selection) => call<AppSnapshot>("sign_in", { selection }),
  cancelLogin: (request_id: RequestId) => call<AppSnapshot>("cancel_login", { request_id }),
  perform: (action: UserAction, request_id: RequestId | null) =>
    call<ActionOutcome>("perform_action", { action, request_id }),
  /** Bring one running client to the front. */
  focusClient: (pid: number) => call<void>("focus_client", { pid }),
  /** Remove the remembered account of a profile, or (null) of all logins without one. */
  forgetAccount: (profile_id: ProfileId | null) => call<void>("forget_account", { profile_id }),

  // profiles
  listProfiles: () => call<Profile[]>("list_profiles"),
  listRemovedProfiles: () => call<Profile[]>("list_removed_profiles"),
  createProfile: (input: ProfileInput) => call<Profile>("create_profile", { input }),
  updateProfile: (id: ProfileId, input: ProfileInput) => call<Profile>("update_profile", { id, input }),
  removeProfile: (id: ProfileId) => call<Profile>("remove_profile", { id }),
  restoreProfile: (id: ProfileId) => call<Profile>("restore_profile", { id }),
  reorderProfiles: (ids: ProfileId[]) => call<void>("reorder_profiles", { ids }),
  profileCards: () => call<ProfileCard[]>("profile_cards"),
  /** `null` takes the picture away. */
  setProfileCard: (id: ProfileId, image: string | null) => call<void>("set_profile_card", { id, image }),
  /** Which part of a picture wider than the card is seen, in percent from the left. */
  setCardPosition: (id: ProfileId, position: number) => call<void>("set_card_position", { id, position }),

  // settings & install
  settings: () => call<Settings>("get_settings"),
  updateSettings: (patch: SettingsPatch) => call<Settings>("update_settings", { patch }),
  /** Opens a native folder picker in Rust. `null` when the user cancels. */
  chooseGameDir: () => call<InstallationReport | null>("choose_game_dir"),
  clearGameDir: () => call<InstallationReport>("clear_game_dir"),
  redetect: () => call<InstallationReport>("redetect_installation"),

  // diagnostics & data
  diagnostics: () => call<DiagnosticsReport>("diagnostics"),
  /** Opens a native save dialog. Returns the written path or `null` if cancelled. */
  exportDiagnostics: () => call<string | null>("export_diagnostics"),
  openFolder: (kind: FolderKind) => call<void>("open_folder", { kind }),
  listBackups: () => call<BackupInfo[]>("list_backups"),
  backupNow: () => call<BackupInfo>("backup_now"),
  restoreBackup: (file_name: string) => call<DataHealth>("restore_backup", { file_name }),
  /** The accounts as a file for another computer; opens a native save dialog. `null` if cancelled. */
  exportAccounts: (name: string) => call<ExportResult | null>("export_accounts", { name }),
  /** Adds the accounts of such a file. Opens a native file picker. `null` if cancelled. */
  importAccounts: () => call<ImportResult | null>("import_accounts"),
  /** Native file picker for a 夜函 setup EXE; validates, starts it, then the app exits. */
  installUpdatePackage: () => call<UpdatePackageResult>("install_update_package"),
  /** The answers of these come through `onUpdate`. */
  checkUpdate: () => call<void>("check_update"),
  startUpdate: () => call<void>("start_update"),
  cancelUpdate: () => call<void>("cancel_update"),
  openReleasePage: () => call<void>("open_release_page"),
  openOfficialSite: () => call<void>("open_official_site"),
  /** The notice about the end of a channel, in the browser. */
  openClosingPage: (channel: ChannelId) => call<void>("open_closing_page", { channel }),

  // window
  windowMinimize: () => call<void>("window_minimize"),
  /** Applies the user's close behaviour (exit or hide to tray). */
  windowClose: () => call<void>("window_close"),
  windowToggleMaximize: () => call<void>("window_toggle_maximize"),
  quit: () => call<void>("quit_app"),
};

export async function onState(handler: (s: AppSnapshot) => void) {
  return (await backend()).listen<AppSnapshot>(EVENTS.state, handler);
}
export async function onUi(handler: (e: UiEffect) => void) {
  return (await backend()).listen<UiEffect>(EVENTS.ui, handler);
}
export async function onProfiles(handler: (p: Profile[]) => void) {
  return (await backend()).listen<Profile[]>(EVENTS.profiles, handler);
}
export async function onSettings(handler: (s: Settings) => void) {
  return (await backend()).listen<Settings>(EVENTS.settings, handler);
}
export async function onUpdate(handler: (u: UpdateStatus) => void) {
  return (await backend()).listen<UpdateStatus>(EVENTS.update, handler);
}
/** Window hidden to tray / minimised, or shown again. */
export async function onVisibility(handler: (visible: boolean) => void) {
  return (await backend()).listen<{ visible: boolean }>(EVENTS.visibility, (p) => handler(p.visible));
}
