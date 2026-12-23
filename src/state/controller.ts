// UI intents → bridge calls. Selecting never starts a login; only the primary button and
// explicit notice actions do. All errors surface as CommandError.message toasts.
import { createContext, useContext, useSyncExternalStore } from "react";
import { api, toCommandError } from "../bridge/api";
import type { AppSnapshot, ChannelId, DataHealth, ImportResult, InstallationReport, Profile, ServerMode, UserAction } from "../bridge/types";
import { providerFor } from "../ui/text";
import { showToast } from "./toasts";
import { store, type Store } from "./store";

export function reportError(e: unknown) {
  showToast({ text: toCommandError(e).message, tone: "error" });
}

export class Controller {
  private inflight = false;
  private listeners = new Set<() => void>();
  constructor(private s: Store = store) {}

  get busy() {
    return this.inflight;
  }
  subscribeBusy(l: () => void) {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  }
  private setBusy(v: boolean) {
    this.inflight = v;
    this.listeners.forEach((l) => l());
  }

  private apply(snap: AppSnapshot | null | undefined) {
    if (snap) this.s.applySnapshot(snap);
  }

  async refresh() {
    try {
      this.apply(await api.snapshot());
    } catch {
      /* state events keep us current */
    }
  }

  async selectProfile(p: Profile) {
    try {
      this.apply(await api.select({ mode: p.mode, profile_id: p.id, channel: p.mode === "channel" ? p.channel : null }));
    } catch (e) {
      reportError(e);
    }
  }

  async selectGuestChannel(channel: ChannelId) {
    try {
      this.apply(await api.select({ mode: "channel", profile_id: null, channel }));
    } catch (e) {
      reportError(e);
    }
  }

  /** Switch tab: restores that tab's last selection. Returns true when the channel tab has nothing chosen yet. */
  async selectTab(mode: ServerMode): Promise<boolean> {
    const cur = this.s.getState().snapshot?.selection;
    if (cur?.mode === mode) return false;
    const sel = this.s.selectionForTab(mode);
    try {
      this.apply(await api.select(sel));
    } catch (e) {
      reportError(e);
    }
    return mode === "channel" && !sel.profile_id && !sel.channel;
  }

  /**
   * Run a snapshot action. Ignored while a previous request from this window is in flight
   * (a second click never starts a second request).
   */
  async run(action: UserAction): Promise<void> {
    const st = this.s.getState();
    const snap = st.snapshot;
    if (!snap) return;
    const rid = snap.login.request_id;
    switch (action) {
      case "pick_channel":
        this.s.emitUi({ kind: "open_channel_picker" });
        return;
      case "switch_account":
        this.s.emitUi({ kind: "open_profile_picker" });
        return;
      case "view_details":
        this.s.emitUi({ kind: "open_diagnostics" });
        return;
      case "show_steps": {
        const p = providerFor(st.providers, snap.selection.mode, snap.selection.channel);
        this.s.emitUi({ kind: "show_steps", provider_id: p?.id ?? "official" });
        return;
      }
      case "choose_install":
        await this.chooseGameDir();
        return;
      case "redetect":
        await this.redetect();
        return;
    }
    if (this.inflight) return;
    this.setBusy(true);
    try {
      if (action === "continue_login") {
        this.apply(await api.beginLogin());
      } else if (action === "cancel" && rid !== null) {
        this.apply(await api.cancelLogin(rid));
      } else {
        const out = await api.perform(action, rid);
        this.apply(out.snapshot);
        if (out.ui) this.s.emitUi(out.ui);
      }
    } catch (e) {
      reportError(e);
    } finally {
      this.setBusy(false);
    }
  }

  async chooseGameDir(): Promise<InstallationReport | null> {
    try {
      const r = await api.chooseGameDir();
      if (r) {
        const usable = r.status === "ready" || r.status === "running";
        showToast({ text: usable ? "已设置游戏位置。" : "这个位置没有找到可用的第五人格。", tone: usable ? "ok" : "error" });
        await this.refresh();
      }
      return r;
    } catch (e) {
      reportError(e);
      return null;
    }
  }

  /** The restored data may be healthy where the current one was read-only: the banner follows. */
  async restoreBackup(fileName: string): Promise<DataHealth> {
    const health = await api.restoreBackup(fileName);
    void this.s.loadCards();
    this.s.set({ health });
    return health;
  }

  /** `null` if cancelled. */
  async importAccounts(): Promise<ImportResult | null> {
    const done = await api.importAccounts();
    if (done?.added) await this.s.loadCards();
    return done;
  }

  async redetect(): Promise<InstallationReport | null> {
    try {
      const r = await api.redetect();
      await this.refresh();
      return r;
    } catch (e) {
      reportError(e);
      return null;
    }
  }
}

export const controller = new Controller();

export const ControllerContext = createContext<Controller>(controller);
export const useController = () => useContext(ControllerContext);

/** True while a primary request from this window is in flight. */
export function usePending(): boolean {
  const c = useController();
  return useSyncExternalStore(
    (l) => c.subscribeBusy(l),
    () => c.busy,
  );
}
