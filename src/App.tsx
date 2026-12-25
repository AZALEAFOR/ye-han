import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "./bridge/api";
import type { AppSnapshot, Profile, ProviderInfo, Settings, UiEffect } from "./bridge/types";
import { Controller, ControllerContext, controller as defaultController, reportError, selectionOf, useController, usePending } from "./state/controller";
import { store as defaultStore, useAppState, type AppState, type Store } from "./state/store";
import { showToast } from "./state/toasts";
import { ChannelChooser } from "./ui/ChannelChooser";
import { Diagnostics } from "./ui/Diagnostics";
import { AccountCard, AddCard, barView, CardLook, FilterTabs, HealthBanner, LoginBar, SearchBox, TopBar, usePassing, Welcome, type Filter } from "./ui/Home";
import { ClosingSheet, type ClosingAsk } from "./ui/ClosingSheet";
import { cardState } from "./ui/labels";
import { Menu, type MenuAt, type MenuItem } from "./ui/Menu";
import { BackgroundEditor, type BackgroundAsk } from "./ui/PictureCropper";
import { ProfileDialog, type ProfileDialogState } from "./ui/ProfileDialog";
import { RunningGames } from "./ui/RunningGames";
import { searchProfiles } from "./ui/search";
import { rehearse } from "./ui/rehearse";
import { importOutcome, SettingsSheet, type SettingsSection } from "./ui/SettingsSheet";
import { StepsDialog } from "./ui/StepsDialog";
import { closingOf, ownershipLine, providerFor } from "./ui/text";
import { changeTheme, useTheme, type Theme } from "./ui/theme";
import { Toasts } from "./ui/Toasts";
import { Wall } from "./ui/Wall";

/** From this many accounts on there is a search field. */
const MANY = 9;

function useMotionPreference(pref: "system" | "reduced" | "full" | undefined) {
  useEffect(() => {
    const mq = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
    const apply = () => {
      const reduced = pref === "reduced" || (pref !== "full" && !!mq?.matches);
      document.documentElement.dataset.motion = reduced ? "reduced" : "full";
    };
    apply();
    mq?.addEventListener?.("change", apply);
    return () => mq?.removeEventListener?.("change", apply);
  }, [pref]);
}

export function App({ store = defaultStore }: { store?: Store }) {
  const state = useAppState((s) => s, store);
  const controller = useMemo(() => (store === defaultStore ? defaultController : new Controller(store)), [store]);
  const readyNotified = useRef(false);

  useMotionPreference(state.settings?.motion);
  // Before the first paint with the settings: the window is shown after it.
  const theme = useTheme(state.settings?.theme);
  useLayoutEffect(() => {
    if (theme && document.documentElement.dataset.theme !== theme) changeTheme(() => void (document.documentElement.dataset.theme = theme));
  }, [theme]);

  useEffect(() => {
    if (store.getState().status === "loading") void store.init();
  }, [store]);

  // Tell Rust the window has painted (it starts hidden).
  useEffect(() => {
    if (state.status === "loading" || readyNotified.current) return;
    readyNotified.current = true;
    const works = state.status === "ready";
    // rAF may be throttled while the native window is still hidden, so race it with a timer.
    let sent = false;
    const notify = () => {
      if (sent) return;
      sent = true;
      void api.uiReady(works).catch(() => {});
    };
    requestAnimationFrame(() => requestAnimationFrame(notify));
    window.setTimeout(notify, 120);
  }, [state.status]);

  let content: ReactNode;
  if (state.status === "ready" && state.snapshot && state.settings) {
    content = <Main store={store} state={state} snapshot={state.snapshot} settings={state.settings} theme={theme} />;
  } else {
    content = (
      <>
        <TopBar />
        {state.status === "error" && (
          <div className="bootfail" role="alert">
            <p>{state.error?.message ?? "夜函没有正常启动。"}</p>
            <button type="button" className="btn btn--main" onClick={() => void store.init()}>
              重试
            </button>
          </div>
        )}
      </>
    );
  }
  return (
    <ControllerContext.Provider value={controller}>
      <div className="app">{content}</div>
    </ControllerContext.Provider>
  );
}

/** The menu of an account, or (`null`) the one for signing in without one. */
type Asked = { of: string | null; at: MenuAt };

function Main({ store, state, snapshot, settings, theme }: { store: Store; state: AppState; snapshot: AppSnapshot; settings: Settings; theme?: Theme }) {
  const controller = useController();
  const pending = usePending();
  const { profiles, providers, cards } = state;
  const { login, selection } = snapshot;
  const readOnly = state.health.state === "newer_version";

  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [menu, setMenu] = useState<Asked | null>(null);
  const [dialog, setDialog] = useState<ProfileDialogState | null>(null);
  const [background, setBackground] = useState<BackgroundAsk | null>(null);
  const [chooser, setChooser] = useState(false);
  const [steps, setSteps] = useState<ProviderInfo | null>(null);
  const [closing, setClosing] = useState<ClosingAsk | null>(null);
  const [settingsOpen, setSettingsOpen] = useState<{ section: SettingsSection } | null>(null);
  const [diag, setDiag] = useState(false);
  const [games, setGames] = useState(false);
  const [announce, setAnnounce] = useState("");
  const page = useRef<HTMLElement>(null);
  /** A new account: shown once it is on the wall. */
  const arrived = useRef<string | null>(null);

  // The cards keep the same functions, so that only those that change are drawn again.
  const latest = useRef({ profiles, providers, snapshot });
  latest.current = { profiles, providers, snapshot };
  const signIn = useCallback(
    (id: string) => {
      const { profiles, providers, snapshot } = latest.current;
      const p = profiles.find((x) => x.id === id);
      if (!p) return;
      const go = () => void controller.signIn(selectionOf(p));
      const provider = providerFor(providers, p.mode, p.channel);
      // What is already open is only brought to the front.
      const open = snapshot.logins.some((l) => l.profile_id === id) || snapshot.games.some((g) => g.profile_id === id);
      if (provider && closingOf(provider)?.over && !open) setClosing({ provider, signIn: go });
      else go();
    },
    [controller],
  );
  const stop = useCallback(
    (id: string) => {
      const entry = latest.current.snapshot.logins.find((l) => l.profile_id === id);
      if (entry?.request_id != null) void controller.cancel(entry.request_id);
    },
    [controller],
  );
  const openMenu = useCallback((of: string, at: MenuAt) => setMenu({ of, at }), []);
  const closeMenu = useCallback(() => setMenu(null), []);
  const openDirect = (at: MenuAt) => setMenu({ of: null, at });
  const closeGames = useCallback(() => setGames(false), []);
  const focusWall = () => page.current?.querySelector<HTMLElement>("[data-nav]")?.focus();

  const onUi = useCallback(
    (e: UiEffect) => {
      switch (e.kind) {
        case "open_profile_picker":
          return focusWall();
        case "open_channel_picker":
          return setChooser(true);
        case "open_install_picker":
          return void controller.chooseGameDir();
        case "open_diagnostics":
          return setDiag(true);
        case "show_steps":
          return setSteps(store.getState().providers.find((p) => p.id === e.provider_id) ?? null);
        case "notice":
          showToast({ text: e.text, tone: e.tone === "error" || e.tone === "warn" || e.tone === "ok" ? e.tone : "neutral", ttl: 6000 });
      }
    },
    [store, controller],
  );
  useEffect(() => {
    const off = store.onUi(onUi);
    return () => void off();
  }, [store, onUi]);

  // Once is enough: the graphics driver keeps what it has prepared.
  useEffect(rehearse, []);

  // Nobody has to answer 「已取消登录。」.
  usePassing(login.phase === "cancelled", () => void controller.run("cancel"));

  const seen = useMemo(() => searchProfiles(filter === "all" ? profiles : profiles.filter((p) => p.mode === filter), providers, query), [filter, profiles, providers, query]);
  const ids = seen.map((p) => p.id);
  useEffect(() => {
    const id = arrived.current;
    if (!id || !ids.includes(id)) return;
    arrived.current = null;
    page.current?.querySelector(`[data-id="${id}"]`)?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
  }, [ids]);

  const addProfile = () => setDialog({ editing: null, defaultMode: filter === "all" ? "official" : filter, defaultChannel: null });
  /** The accounts on screen change places among themselves; those filtered out keep theirs. */
  const reorder = (order: string[], moved: string) => {
    const put = [...order];
    void controller.reorder(profiles.map((p) => (order.includes(p.id) ? put.shift()! : p.id)));
    setAnnounce(`「${profiles.find((p) => p.id === moved)?.remark}」移到第 ${order.indexOf(moved) + 1} 位`);
  };
  const setCard = (p: Profile) =>
    setBackground({
      card: cards[p.id] ?? null,
      over: (
        <div className="card card--photo">
          <CardLook kind={p.avatar} card={null} avatar={p.avatar_image} name={p.remark} sub={ownershipLine(p, providers)} bare />
        </div>
      ),
      done: (card) => void controller.saveCard(p.id, card, cards[p.id] ?? null),
    });

  const chosen = menu?.of ? profiles.find((p) => p.id === menu.of) : undefined;
  const its = chosen && providerFor(providers, chosen.mode, chosen.channel);
  const items: MenuItem[] = chosen
    ? [
        { label: "编辑账号", icon: "edit", disabled: readOnly, run: () => setDialog({ editing: chosen, defaultMode: chosen.mode, defaultChannel: chosen.channel }) },
        { label: "更换背景", icon: "picture", disabled: readOnly, run: () => setCard(chosen) },
        { label: "移到最前", icon: "to-top", disabled: readOnly || seen[0]?.id === chosen.id, run: () => reorder([chosen.id, ...ids.filter((id) => id !== chosen.id)], chosen.id) },
        its?.closing ? { label: "转到官服", icon: "info", run: () => setClosing({ provider: its }) } : { label: "登录步骤", icon: "info", run: () => setSteps(its ?? null) },
        { label: "清除保存的登录", icon: "undo", run: () => void controller.forget(chosen) },
        { label: "移除账号", icon: "remove", red: true, disabled: readOnly, run: () => void controller.remove(chosen) },
      ]
    : [
        { label: "登录官服", icon: "arrow", run: () => void controller.signIn({ mode: "official", profile_id: null, channel: null }) },
        { label: "登录渠道服…", icon: "arrow", run: () => setChooser(true) },
      ];

  const bar =
    snapshot.install.status === "checking"
      ? null
      : barView(
          { snapshot, profiles, cards, providers },
          { action: (a) => void controller.run(a), focus: (pid) => void api.focusClient(pid).catch(reportError), games: () => setGames(true) },
        );

  // Dev preview only: `&open=settings|data|update|add|edit|menu|background|channels|steps|diag|games` (stripped from production builds).
  // eslint-disable-next-line react-hooks/rules-of-hooks
  if (import.meta.env.DEV)
    useDevOpen({
      settings: () => setSettingsOpen({ section: null }),
      data: () => setSettingsOpen({ section: "data" }),
      update: () => setSettingsOpen({ section: "update" }),
      add: addProfile,
      edit: () => setDialog({ editing: profiles[1], defaultMode: "official", defaultChannel: null }),
      menu: () => openMenu(profiles[0].id, { x: 316, y: 128, end: true }),
      background: () => setCard(profiles[1]),
      channels: () => setChooser(true),
      steps: () => setSteps(providers.find((p) => p.id === "channel:bilibili") ?? null),
      diag: () => setDiag(true),
      games: () => setGames(true),
    });

  return (
    <>
      <TopBar
        theme={theme}
        onTheme={(t) => void api.updateSettings({ theme: t }).catch(reportError)}
        onSettings={() => setSettingsOpen({ section: null })}
        update={state.update}
        onUpdate={() => setSettingsOpen({ section: "update" })}
      >
        {profiles.length > 0 && <FilterTabs value={filter} onChange={setFilter} />}
        {(profiles.length >= MANY || query) && <SearchBox value={query} onChange={setQuery} onEnter={focusWall} />}
      </TopBar>
      <main ref={page} className={`home scrolls${bar ? " home--bar" : ""}`}>
        <HealthBanner health={state.health} onOpenData={() => setSettingsOpen({ section: "data" })} />
        {profiles.length === 0 ? (
          <Welcome
            readOnly={readOnly}
            onAdd={addProfile}
            onDirect={openDirect}
            onImport={() =>
              void controller.importAccounts().then((done) => {
                if (done) showToast(importOutcome(done));
              }, reportError)
            }
          />
        ) : (
          <>
            <Wall label="账号" ids={ids} fixed={readOnly || !!query} onOrder={reorder} last={!query && <AddCard onAdd={addProfile} onDirect={openDirect} readOnly={readOnly} />}>
              {(id) => {
                const p = profiles.find((x) => x.id === id);
                if (!p) return null;
                const entry = snapshot.logins.find((l) => l.profile_id === id);
                const playing = entry?.phase === "in_game" || snapshot.games.some((g) => g.profile_id === id);
                return (
                  <AccountCard
                    {...cardState(entry, playing, pending.has(id), !!closingOf(providerFor(providers, p.mode, p.channel))?.over)}
                    profile={p}
                    card={cards[id] ?? null}
                    owner={ownershipLine(p, providers)}
                    last={selection.profile_id === id}
                    menuOpen={menu?.of === id}
                    onSignIn={signIn}
                    onStop={stop}
                    onMenu={openMenu}
                  />
                );
              }}
            </Wall>
            {query && ids.length === 0 && (
              <div className="nobody" role="status">
                <b>没有找到「{query}」</b>
                <button type="button" className="link" onClick={() => setQuery("")}>
                  清除搜索
                </button>
              </div>
            )}
          </>
        )}
      </main>
      <LoginBar view={bar} />
      <p className="sr-only" aria-live="polite">
        {announce}
      </p>

      <Menu at={menu?.at ?? null} label={chosen ? `「${chosen.remark}」` : "直接登录"} items={items} onClose={closeMenu} />
      <BackgroundEditor ask={background} onClose={() => setBackground(null)} />
      <ProfileDialog
        state={dialog}
        card={(dialog?.editing && cards[dialog.editing.id]) ?? null}
        onClose={() => setDialog(null)}
        providers={providers}
        recent={settings.recent_channels}
        onShowDetails={setSteps}
        onClosing={(provider) => setClosing({ provider })}
        onSaved={(p, created) => {
          if (!created) return;
          arrived.current = p.id;
          setQuery("");
          if (filter !== "all" && filter !== p.mode) setFilter("all");
          void controller.select(p);
        }}
      />
      <ChannelChooser
        open={chooser}
        onClose={() => setChooser(false)}
        providers={providers}
        recent={settings.recent_channels}
        current={null}
        onChoose={(channel) => void controller.signIn({ mode: "channel", profile_id: null, channel })}
        onDetails={setSteps}
        onClosing={(provider) => setClosing({ provider })}
      />
      <RunningGames open={games} onClose={closeGames} games={snapshot.games} profiles={profiles} cards={cards} providers={providers} />
      <StepsDialog provider={steps} onClose={() => setSteps(null)} />
      <ClosingSheet ask={closing} onClose={() => setClosing(null)} />
      <SettingsSheet
        open={!!settingsOpen}
        focusSection={settingsOpen?.section ?? null}
        onClose={() => setSettingsOpen(null)}
        settings={settings}
        install={snapshot.install}
        app={state.app}
        update={state.update}
        profiles={profiles}
        providers={providers}
        readOnly={readOnly}
        onDiagnostics={() => setDiag(true)}
      />
      <Diagnostics open={diag} onClose={() => setDiag(false)} />
      <Toasts />
    </>
  );
}

function useDevOpen(windows: Record<string, () => void>) {
  const done = useRef(false);
  useEffect(() => {
    if (done.current) return;
    done.current = true;
    const t = window.setTimeout(() => windows[new URLSearchParams(location.search).get("open") ?? ""]?.(), 300);
    return () => {
      window.clearTimeout(t);
      done.current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}
