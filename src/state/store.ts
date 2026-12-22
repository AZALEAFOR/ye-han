// Single source of UI truth, fed by bootstrap + Rust events. Snapshots older than the
// current revision are dropped so a late reply never overwrites newer state.
import { useSyncExternalStore } from "react";
import { api, onProfiles, onSettings, onVisibility, onState, onUi, onUpdate, toCommandError } from "../bridge/api";
import type {
  AppInfo,
  AppSnapshot,
  ChannelId,
  CommandError,
  DataHealth,
  Profile,
  ProfileId,
  ProviderInfo,
  Selection,
  ServerMode,
  Settings,
  UiEffect,
  UpdateStatus,
} from "../bridge/types";

export interface TabMemory {
  official: { profile_id: ProfileId | null };
  channel: { profile_id: ProfileId | null; channel: ChannelId | null };
}

export interface AppState {
  status: "loading" | "ready" | "error";
  error: CommandError | null;
  app: AppInfo | null;
  health: DataHealth;
  settings: Settings | null;
  profiles: Profile[];
  /** Background pictures of the accounts that have one. */
  cards: Record<ProfileId, string>;
  providers: ProviderInfo[];
  snapshot: AppSnapshot | null;
  memory: TabMemory;
  update: UpdateStatus;
}

type Listener = () => void;
type UiListener = (e: UiEffect) => void;

const initial: AppState = {
  status: "loading",
  error: null,
  app: null,
  health: { state: "healthy" },
  settings: null,
  profiles: [],
  cards: {},
  providers: [],
  snapshot: null,
  memory: { official: { profile_id: null }, channel: { profile_id: null, channel: null } },
  update: { state: "idle" },
};

function sortProfiles(p: Profile[]): Profile[] {
  return p.filter((x) => !x.deleted_at).sort((a, b) => a.sort_order - b.sort_order);
}

function remember(memory: TabMemory, sel: Selection): TabMemory {
  if (sel.mode === "official") return { ...memory, official: { profile_id: sel.profile_id } };
  if (!sel.profile_id && !sel.channel) return memory;
  return { ...memory, channel: { profile_id: sel.profile_id, channel: sel.channel } };
}

export class Store {
  private state: AppState = initial;
  private listeners = new Set<Listener>();
  private uiListeners = new Set<UiListener>();
  private unlisten: (() => void)[] = [];

  getState = () => this.state;
  subscribe = (l: Listener) => {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  };
  onUi(l: UiListener) {
    this.uiListeners.add(l);
    return () => this.uiListeners.delete(l);
  }
  emitUi(e: UiEffect) {
    this.uiListeners.forEach((l) => l(e));
  }

  set(patch: Partial<AppState>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
  }

  /** Accept a snapshot unless it is older than what we already show. */
  applySnapshot = (s: AppSnapshot) => {
    const cur = this.state.snapshot;
    if (cur && s.revision < cur.revision) return;
    this.set({ snapshot: s, memory: remember(this.state.memory, s.selection) });
  };

  setProfiles = (p: Profile[]) => this.set({ profiles: sortProfiles(p) });
  setSettings = (s: Settings) => this.set({ settings: s });
  setUpdate = (u: UpdateStatus) => this.set({ update: u });
  setCard = (id: ProfileId, image: string | null) => {
    const { [id]: _, ...rest } = this.state.cards;
    this.set({ cards: image ? { ...rest, [id]: image } : rest });
  };
  /** They are large, so they do not come with every change of the profiles. */
  loadCards = () =>
    api.profileCards().then(
      (list) => this.set({ cards: Object.fromEntries(list.map((c) => [c.profile_id, c.image])) }),
      () => {},
    );

  private initing: Promise<void> | null = null;

  /** Idempotent while in flight (StrictMode runs effects twice in development). */
  init(): Promise<void> {
    if (this.initing) return this.initing;
    this.initing = this.doInit().finally(() => {
      this.initing = null;
    });
    return this.initing;
  }

  private async doInit() {
    this.dispose();
    let told = false;
    try {
      // Subscribe first so nothing pushed during bootstrap is lost.
      this.unlisten.push(
        await onState(this.applySnapshot),
        await onUi((e) => this.emitUi(e)),
        await onProfiles(this.setProfiles),
        await onSettings(this.setSettings),
        await onUpdate((u) => {
          told = true;
          this.setUpdate(u);
        }),
        await onVisibility((visible) => window.dispatchEvent(new CustomEvent("yehan:visibility", { detail: visible }))),
      );
      // Together, so that the first picture of the window is already the final one.
      const [b] = await Promise.all([api.bootstrap(), this.loadCards()]);
      const st = b.settings;
      let memory: TabMemory = {
        official: { profile_id: st.last_official_profile },
        channel: { profile_id: st.last_channel_profile, channel: null },
      };
      const chProfile = b.profiles.find((p) => p.id === st.last_channel_profile);
      memory.channel.channel = chProfile?.channel ?? st.last_channel_guest;
      memory = remember(memory, b.snapshot.selection);
      const cur = this.state.snapshot;
      this.set({
        status: "ready",
        app: b.app,
        health: b.health,
        settings: this.state.settings ?? st,
        profiles: sortProfiles(b.profiles),
        providers: b.providers,
        snapshot: cur && cur.revision > b.snapshot.revision ? cur : b.snapshot,
        memory,
        update: told ? this.state.update : b.update,
      });
    } catch (e) {
      this.set({ status: "error", error: toCommandError(e) });
    }
  }

  dispose() {
    this.unlisten.forEach((u) => u());
    this.unlisten = [];
  }

  /** Selection for a tab, from what that tab last showed. */
  selectionForTab(mode: ServerMode): Selection {
    const m = this.state.memory;
    if (mode === "official") return { mode, profile_id: m.official.profile_id, channel: null };
    return { mode, profile_id: m.channel.profile_id, channel: m.channel.channel };
  }
}

export const store = new Store();

export function useAppState<T>(selector: (s: AppState) => T, s: Store = store): T {
  return useSyncExternalStore(s.subscribe, () => selector(s.getState()));
}
