import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./bridge/api";
import type { ProviderInfo, ServerMode, UiEffect, UserAction } from "./bridge/types";
import { Controller, ControllerContext, controller as defaultController } from "./state/controller";
import { store as defaultStore, useAppState, type Store } from "./state/store";
import { Art } from "./ui/Art";
import { ChannelChooser } from "./ui/ChannelChooser";
import { Diagnostics } from "./ui/Diagnostics";
import { ExpiredCard, HealthBanner, Hero, LoginNotice, PrimaryButton, ProfileSelector, SecondaryActions, ServerTabs, StatusLine, TitleBar } from "./ui/Home";
import { ManageProfiles } from "./ui/ManageProfiles";
import { ProfileDialog, type ProfileDialogState } from "./ui/ProfileDialog";
import { ProfilePicker } from "./ui/ProfilePicker";
import { SettingsSheet, type SettingsSection } from "./ui/SettingsSheet";
import { StepsDialog } from "./ui/StepsDialog";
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
  const [steps, setSteps] = useState<{ provider: ProviderInfo; switching: boolean } | null>(null);
  const [settingsOpen, setSettingsOpen] = useState<{ section: SettingsSection } | null>(null);
  const [diag, setDiag] = useState(false);
  const selectorRef = useRef<HTMLButtonElement>(null);
  const gearRef = useRef<HTMLButtonElement>(null);
  const readyNotified = useRef(false);

  useMotionPreference(settings?.motion);

  useEffect(() => {
    if (store.getState().status === "loading") void store.init();
  }, [store]);

  // Tell Rust the window has painted (it starts hidden).
  useEffect(() => {
    if (state.status === "loading" || readyNotified.current) return;
    readyNotified.current = true;
    // rAF may be throttled while the native window is still hidden, so race it with a timer.
    let sent = false;
    const notify = () => {
      if (sent) return;
      sent = true;
      void api.uiReady().catch(() => {});
    };
    requestAnimationFrame(() => requestAnimationFrame(notify));
    window.setTimeout(notify, 120);
  }, [state.status]);

  const showSteps = useCallback(
    (provider: ProviderInfo | undefined | null) => {
      if (!provider) return;
      setSteps({ provider, switching: store.getState().snapshot?.login.phase === "game_busy" });
    },
    [store],
  );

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
          showSteps(store.getState().providers.find((p) => p.id === e.provider_id));
          break;
      }
    },
    [store, showSteps, controller],
  );
  useEffect(() => {
    const off = store.onUi(onUi);
    return () => {
      off();
    };
  }, [store, onUi]);

  // Dev preview only: `&open=profiles|channels|settings|manage|add|steps|diag` (stripped from production builds).
  // eslint-disable-next-line react-hooks/rules-of-hooks
  if (import.meta.env.DEV)
    useDevOpen(state.status === "ready", {
      setPicker,
      setSettingsOpen,
      setManage,
      setDiag,
      addProfile: () => setDialog({ editing: null, defaultMode: "official", defaultChannel: null }),
      steps: () => showSteps(store.getState().providers.find((p) => p.id === "channel:bilibili")),
    });

  if (state.status !== "ready" || !snapshot || !settings) {
    return (
      <ControllerContext.Provider value={controller}>
        <div className="app app--loading">
          <Art />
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
  const expired = login.phase === "expired";
  const showNotice = !expired && login.message.trim().length > 0 && snapshot.install.status !== "checking";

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
        <Art />
        <TitleBar onSettings={() => setSettingsOpen({ section: null })} settingsRef={gearRef} />
        <main
          className="column"
          id="home-panel"
          role="tabpanel"
          aria-labelledby={`tab-${mode}`}
        >
          <HealthBanner health={state.health} onOpenData={() => setSettingsOpen({ section: "data" })} />
          <Hero />
          <ServerTabs mode={mode} onChange={onTab} />
          <ProfileSelector ref={selectorRef} snapshot={snapshot} profiles={profiles} providers={providers} expanded={picker !== null} onOpen={openSelector} />
          <div className="action">
            {expired ? (
              <ExpiredCard snapshot={snapshot} onAction={onAction} />
            ) : (
              <PrimaryButton snapshot={snapshot} hasProfile={hasProfile} chooserOpen={picker === "channels"} onAction={onAction} />
            )}
          </div>
          <div className="below">
            {showNotice ? (
              <LoginNotice snapshot={snapshot} hasProfile={hasProfile} onAction={onAction} />
            ) : (
              !expired && <SecondaryActions onAdd={addProfile} onManage={() => setManage(true)} readOnly={readOnly} />
            )}
          </div>
        </main>
        <StatusLine snapshot={snapshot} onDetails={() => setSettingsOpen({ section: "game" })} />

        <ProfilePicker
          open={picker === "profiles"}
          onClose={() => setPicker((p) => (p === "profiles" ? null : p))}
          anchor={selectorRef}
          profiles={profiles}
          providers={providers}
          currentId={snapshot.selection.profile_id}
          channelMode={mode === "channel"}
          readOnly={readOnly}
          onSelect={(p) => void controller.selectProfile(p)}
          onAdd={addProfile}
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
          onDetails={(p) => showSteps(p)}
        />
        <ProfileDialog
          state={dialog}
          onClose={() => setDialog(null)}
          providers={providers}
          recent={settings.recent_channels}
          onShowDetails={(p) => showSteps(p)}
          onSaved={(p, created) => {
            if (created && !manage) void controller.selectProfile(p);
          }}
        />
        <ManageProfiles
          open={manage}
          onClose={() => setManage(false)}
          profiles={profiles}
          providers={providers}
          readOnly={readOnly}
          onEdit={(p) => setDialog({ editing: p, defaultMode: p.mode, defaultChannel: p.channel })}
          onAdd={addProfile}
        />
        <StepsDialog provider={steps?.provider ?? null} switching={!!steps?.switching} onClose={() => setSteps(null)} />
        <SettingsSheet
          open={!!settingsOpen}
          focusSection={settingsOpen?.section ?? null}
          onClose={() => setSettingsOpen(null)}
          settings={settings}
          install={snapshot.install}
          app={state.app}
          readOnly={readOnly}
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
      else if (o === "add") h.addProfile();
      else if (o === "steps") h.steps();
    }, 300);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);
}
