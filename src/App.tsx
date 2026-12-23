import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api } from "./bridge/api";
import type { ProviderInfo, ServerMode, UiEffect, UserAction } from "./bridge/types";
import { Controller, ControllerContext, controller as defaultController, reportError } from "./state/controller";
import { store as defaultStore, useAppState, type Store } from "./state/store";
import { Art } from "./ui/Art";
import { ChannelChooser } from "./ui/ChannelChooser";
import { Diagnostics } from "./ui/Diagnostics";
import { HealthBanner, Hero, LoginNotice, PrimaryButton, ProfileSelector, SecondaryActions, ServerTabs, SignedOutCard, StatusLine, TitleBar } from "./ui/Home";
import { ManageProfiles } from "./ui/ManageProfiles";
import { ProfileDialog, type ProfileDialogState } from "./ui/ProfileDialog";
import { ProfilePicker } from "./ui/ProfilePicker";
import { RunningGames } from "./ui/RunningGames";
import { SettingsSheet, type SettingsSection } from "./ui/SettingsSheet";
import { StepsDialog } from "./ui/StepsDialog";
import { useTheme } from "./ui/theme";
import { showToast } from "./state/toasts";
import { Toasts } from "./ui/Toasts";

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
  const { snapshot, settings, profiles, providers } = state;

  const [picker, setPicker] = useState<"profiles" | "channels" | null>(null);
  const [dialog, setDialog] = useState<ProfileDialogState | null>(null);
  const [manage, setManage] = useState(false);
  const [steps, setSteps] = useState<ProviderInfo | null>(null);
  const [settingsOpen, setSettingsOpen] = useState<{ section: SettingsSection } | null>(null);
  const [diag, setDiag] = useState(false);
  const [games, setGames] = useState(false);
  const gamesRef = useRef<HTMLButtonElement>(null);
  const selectorRef = useRef<HTMLButtonElement>(null);
  const gearRef = useRef<HTMLButtonElement>(null);
  const readyNotified = useRef(false);

  const closeGames = useCallback(() => setGames(false), []);

  useMotionPreference(settings?.motion);
  // Before the first paint with the settings: the window is shown after it.
  const theme = useTheme(settings?.theme);
  useLayoutEffect(() => {
    if (theme) document.documentElement.dataset.theme = theme;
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

  const onUi = useCallback(
    (e: UiEffect) => {
      switch (e.kind) {
        case "open_profile_picker":
          setPicker("profiles");
          break;
        case "open_channel_picker":
          setPicker("channels");
          break;
        case "open_install_picker":
          void controller.chooseGameDir();
          break;
        case "open_diagnostics":
          setDiag(true);
          break;
        case "show_steps":
          setSteps(store.getState().providers.find((p) => p.id === e.provider_id) ?? null);
          break;
        case "notice":
          showToast({ text: e.text, tone: e.tone === "error" || e.tone === "warn" || e.tone === "ok" ? e.tone : "neutral", ttl: 6000 });
          break;
      }
    },
    [store, controller],
  );
  useEffect(() => {
    const off = store.onUi(onUi);
    return () => {
      off();
    };
  }, [store, onUi]);

  // Dev preview only: `&open=profiles|channels|settings|manage|add|steps|diag|games` (stripped from production builds).
  // eslint-disable-next-line react-hooks/rules-of-hooks
  if (import.meta.env.DEV)
    useDevOpen(state.status === "ready", {
      setPicker,
      setSettingsOpen,
      setManage,
      setDiag,
      setGames,
      addProfile: () => setDialog({ editing: null, defaultMode: "official", defaultChannel: null }),
      steps: () => setSteps(store.getState().providers.find((p) => p.id === "channel:bilibili") ?? null),
    });

  if (state.status !== "ready" || !snapshot || !settings) {
    return (
      <ControllerContext.Provider value={controller}>
        <div className="app app--loading">
          <Art theme={state.status === "loading" ? null : (theme ?? "dark")} />
          <TitleBar onSettings={() => {}} settingsRef={gearRef} />
          {state.status === "error" && (
            <div className="bootfail" role="alert">
              <p className="bootfail__msg">{state.error?.message ?? "夜函没有正常启动。"}</p>
              <button type="button" className="outlinebtn outlinebtn--sm" onClick={() => void store.init()}>
                重试
              </button>
            </div>
          )}
        </div>
      </ControllerContext.Provider>
    );
  }

  const mode = snapshot.selection.mode;
  const currentProfile = snapshot.selection.profile_id ? profiles.find((p) => p.id === snapshot.selection.profile_id) : undefined;
  const hasProfile = !!currentProfile;
  const readOnly = state.health.state === "newer_version";
  const login = snapshot.login;
  const signedOut = login.phase === "signed_out";
  const showNotice = !signedOut && login.message.trim().length > 0 && snapshot.install.status !== "checking";

  const onAction = (a: UserAction) => void controller.run(a);
  const onTab = (m: ServerMode) => {
    void controller.selectTab(m).then((needsChannel) => {
      if (needsChannel) setPicker("channels");
    });
  };
  const openSelector = () => {
    if (mode === "channel" && !profiles.some((p) => p.mode === "channel")) setPicker("channels");
    else setPicker("profiles");
  };
  const addProfile = () => {
    setPicker(null);
    setDialog({ editing: null, defaultMode: mode, defaultChannel: mode === "channel" ? snapshot.selection.channel : null });
  };

  return (
    <ControllerContext.Provider value={controller}>
      <div className="app">
        <Art theme={theme ?? "dark"} />
        <TitleBar
          onSettings={() => setSettingsOpen({ section: null })}
          settingsRef={gearRef}
          update={state.update}
          onUpdate={() => setSettingsOpen({ section: "update" })}
          theme={theme}
          onTheme={(t) => void api.updateSettings({ theme: t }).catch(reportError)}
        />
        <main
          className="column"
          id="home-panel"
          role="tabpanel"
          aria-labelledby={`tab-${mode}`}
        >
          <HealthBanner health={state.health} onOpenData={() => setSettingsOpen({ section: "data" })} />
          <Hero />
          <ServerTabs mode={mode} onChange={onTab} />
          <ProfileSelector ref={selectorRef} snapshot={snapshot} profiles={profiles} cards={state.cards} providers={providers} expanded={picker !== null} onOpen={openSelector} />
          <div className="action">
            {signedOut ? (
              <SignedOutCard snapshot={snapshot} onAction={onAction} />
            ) : (
              <PrimaryButton snapshot={snapshot} hasProfile={hasProfile} chooserOpen={picker === "channels"} onAction={onAction} />
            )}
          </div>
          <div className="below">
            {showNotice && <LoginNotice snapshot={snapshot} hasProfile={hasProfile} onAction={onAction} />}
            {!signedOut && (!showNotice || login.phase === "cancelled") && (
              <SecondaryActions onAdd={addProfile} onManage={() => setManage(true)} readOnly={readOnly} />
            )}
          </div>
        </main>
        <StatusLine snapshot={snapshot} onDetails={() => setSettingsOpen({ section: "game" })} onGames={() => setGames(true)} gamesRef={gamesRef} />

        <ProfilePicker
          open={picker === "profiles"}
          onClose={() => setPicker((p) => (p === "profiles" ? null : p))}
          anchor={selectorRef}
          profiles={profiles}
          providers={providers}
          games={snapshot.games}
          currentId={snapshot.selection.profile_id}
          channelMode={mode === "channel"}
          readOnly={readOnly}
          onSelect={(p) => void controller.selectProfile(p)}
          onAdd={addProfile}
          onManage={() => setManage(true)}
          onPickChannel={() => setPicker("channels")}
        />
        <ChannelChooser
          open={picker === "channels"}
          onClose={() => setPicker((p) => (p === "channels" ? null : p))}
          anchor={selectorRef}
          providers={providers}
          recent={settings.recent_channels}
          current={mode === "channel" && !snapshot.selection.profile_id ? snapshot.selection.channel : null}
          onChoose={(c) => void controller.selectGuestChannel(c)}
          onDetails={setSteps}
        />
        <ProfileDialog
          state={dialog}
          onClose={() => setDialog(null)}
          providers={providers}
          recent={settings.recent_channels}
          onShowDetails={setSteps}
          onSaved={(p, created) => {
            if (created && !manage) void controller.selectProfile(p);
          }}
        />
        <ManageProfiles
          open={manage}
          onClose={() => setManage(false)}
          profiles={profiles}
          cards={state.cards}
          onCard={store.setCard}
          reloadCards={store.loadCards}
          providers={providers}
          currentId={snapshot.selection.profile_id}
          readOnly={readOnly}
          onEdit={(p) => setDialog({ editing: p, defaultMode: p.mode, defaultChannel: p.channel })}
          onAdd={addProfile}
          onSelect={(p) => void controller.selectProfile(p)}
        />
        <RunningGames open={games} onClose={closeGames} anchor={selectorRef} returnFocus={gamesRef} games={snapshot.games} profiles={profiles} providers={providers} />
        <StepsDialog provider={steps} onClose={() => setSteps(null)} />
        <SettingsSheet
          open={!!settingsOpen}
          focusSection={settingsOpen?.section ?? null}
          onClose={() => setSettingsOpen(null)}
          settings={settings}
          install={snapshot.install}
          app={state.app}
          update={state.update}
          onDiagnostics={() => setDiag(true)}
        />
        <Diagnostics open={diag} onClose={() => setDiag(false)} />
        <Toasts />
      </div>
    </ControllerContext.Provider>
  );
}

function useDevOpen(
  ready: boolean,
  h: {
    setPicker: (v: "profiles" | "channels") => void;
    setSettingsOpen: (v: { section: SettingsSection }) => void;
    setManage: (v: boolean) => void;
    setDiag: (v: boolean) => void;
    setGames: (v: boolean) => void;
    addProfile: () => void;
    steps: () => void;
  },
) {
  const done = useRef(false);
  useEffect(() => {
    if (!ready || done.current) return;
    done.current = true;
    const o = new URLSearchParams(location.search).get("open");
    const t = window.setTimeout(() => {
      if (o === "profiles" || o === "channels") h.setPicker(o);
      else if (o === "settings") h.setSettingsOpen({ section: null });
      else if (o === "manage") h.setManage(true);
      else if (o === "diag") h.setDiag(true);
      else if (o === "games") h.setGames(true);
      else if (o === "add") h.addProfile();
      else if (o === "steps") h.steps();
    }, 300);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);
}
