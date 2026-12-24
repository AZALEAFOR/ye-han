// UI intents → bridge calls. All errors surface as CommandError.message toasts.
import { createContext, useContext, useSyncExternalStore } from "react";
import { api, toCommandError } from "../bridge/api";
import type { AppSnapshot, DataHealth, ImportResult, InstallationReport, Profile, RequestId, Selection, UserAction } from "../bridge/types";
import { providerFor } from "../ui/text";
import { showToast } from "./toasts";
import { store, type Card, type Store } from "./store";

export function reportError(e: unknown) {
  showToast({ text: toCommandError(e).message, tone: "error" });
}

export const selectionOf = (p: Profile): Selection => ({ mode: p.mode, profile_id: p.id, channel: p.mode === "channel" ? p.channel : null });

/** Names whose login a request is about: an account, or a server without one. */
const keyOf = (s: Selection) => s.profile_id ?? `${s.mode}:${s.channel ?? ""}`;

export class Controller {
  /** Requests on their way: a second click never starts a second one. */
  private pending: ReadonlySet<string> = new Set();
  private listeners = new Set<() => void>();
  constructor(private s: Store = store) {}

  getPending = () => this.pending;
  subscribePending = (l: () => void) => {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  };
  private async once(key: string, fn: () => Promise<void>) {
    if (this.pending.has(key)) return;
    const mark = (on: boolean) => {
      const next = new Set(this.pending);
      if (on) next.add(key);
      else next.delete(key);
      this.pending = next;
      this.listeners.forEach((l) => l());
    };
    mark(true);
    try {
      await fn();
    } catch (e) {
      reportError(e);
    } finally {
      mark(false);
    }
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

  /** The account to sign in next; nothing is started. */
  async select(p: Profile) {
    try {
      this.apply(await api.select(selectionOf(p)));
    } catch (e) {
      reportError(e);
    }
  }

  /** Sign in, or bring the game or login window to the front if it is already open. */
  signIn = (to: Selection) => this.once(keyOf(to), async () => this.apply(await api.signIn(to)));

  cancel = (id: RequestId) => this.once(`cancel:${id}`, async () => this.apply(await api.cancelLogin(id)));

  /** Run an action of the login that belongs to the current selection. */
  async run(action: UserAction): Promise<void> {
    const st = this.s.getState();
    const snap = st.snapshot;
    if (!snap) return;
    const rid = snap.login.request_id;
    switch (action) {
      case "pick_channel":
        return this.s.emitUi({ kind: "open_channel_picker" });
      case "switch_account":
        return this.s.emitUi({ kind: "open_profile_picker" });
      case "view_details":
        return this.s.emitUi({ kind: "open_diagnostics" });
      case "show_steps":
        return this.s.emitUi({ kind: "show_steps", provider_id: providerFor(st.providers, snap.selection.mode, snap.selection.channel)?.id ?? "official" });
      case "choose_install":
        await this.chooseGameDir();
        return;
      case "redetect":
        await this.redetect();
        return;
      case "continue_login":
      case "retry":
        return this.signIn(snap.selection);
      case "cancel":
        if (rid !== null) await this.cancel(rid);
        return;
      default:
        return this.once(`act:${rid}`, async () => {
          const out = await api.perform(action, rid);
          this.apply(out.snapshot);
          if (out.ui) this.s.emitUi(out.ui);
        });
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

  /** Another picture (`image`), another part of the same one, or none. */
  async saveCard(id: string, card: Card | null, old: Card | null): Promise<boolean> {
    try {
      if (card?.image !== old?.image) await api.setProfileCard(id, card?.image ?? null);
      if (card && card.position !== (card.image === old?.image ? old.position : 50)) await api.setCardPosition(id, card.position);
      this.s.setCard(id, card);
      return true;
    } catch (e) {
      reportError(e);
      return false;
    }
  }

  /** Takes the account off the wall. Undo means as if nothing had happened: same place, same
   *  selection. */
  async remove(p: Profile) {
    const st = this.s.getState();
    const place = st.profiles.findIndex((x) => x.id === p.id);
    const wasCurrent = st.snapshot?.selection.profile_id === p.id;
    const undo = async () => {
      const back = await api.restoreProfile(p.id);
      const ids = (await api.listProfiles()).map((x) => x.id).filter((id) => id !== p.id);
      ids.splice(place, 0, p.id);
      await api.reorderProfiles(ids);
      await this.s.loadCards();
      if (wasCurrent) await this.select(back);
    };
    try {
      await api.removeProfile(p.id);
      showToast({ text: `已移除「${p.remark}」`, tone: "neutral", action: { label: "撤销", run: () => void undo().catch(reportError) } });
    } catch (e) {
      reportError(e);
    }
  }

  /** At once on screen; back again if it could not be saved. */
  async reorder(ids: string[]) {
    const before = this.s.getState().profiles;
    this.s.arrange(ids);
    try {
      await api.reorderProfiles(ids);
    } catch (e) {
      this.s.setProfiles(before);
      reportError(e);
    }
  }

  async forget(p: Profile) {
    try {
      await api.forgetAccount(p.id);
      showToast({ text: `已清除「${p.remark}」保存的登录，下次会重新询问账号。`, tone: "ok" });
    } catch (e) {
      reportError(e);
    }
  }

  reloadCards = () => this.s.loadCards();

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
}

export const controller = new Controller();

export const ControllerContext = createContext<Controller>(controller);
export const useController = () => useContext(ControllerContext);

/** The accounts whose login was asked for and not yet answered. */
export function usePending(): ReadonlySet<string> {
  const c = useController();
  return useSyncExternalStore(c.subscribePending, c.getPending);
}
