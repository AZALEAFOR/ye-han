// The main window: title bar, the left action column and the status line.
import { forwardRef, useRef, useState, type KeyboardEvent } from "react";
import { api } from "../bridge/api";
import type { AppSnapshot, DataHealth, Profile, ProviderInfo, ServerMode, UpdateStatus, UserAction } from "../bridge/types";
import { reportError, usePending } from "../state/controller";
import { Icon } from "./icons/Icon";
import { BrokenSealEnvelope, CompassMark, LogoMark, Medallion, MonogramSeal } from "./icons/Brass";
import { actionHint, actionLabel, isWaitingPhase } from "./labels";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { SERIF } from "./serif";
import { channelName, ownershipLine } from "./text";
import type { Theme } from "./theme";
import { percent } from "./UpdateSection";

/* ---------------------------------------------------------------- title bar */

export function TitleBar({
  onSettings,
  settingsRef,
  update,
  onUpdate,
  theme,
  onTheme,
}: {
  onSettings: () => void;
  settingsRef: React.Ref<HTMLButtonElement>;
  update?: UpdateStatus;
  onUpdate?: () => void;
  /** The colours on screen, once they are known. */
  theme?: Theme;
  onTheme?: (t: Theme) => void;
}) {
  const other: Theme = theme === "light" ? "dark" : "light";
  const change = `切换到${other === "light" ? "浅色" : "深色"}`;
  const win = (fn: () => Promise<void>) => () => fn().catch(reportError);
  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region>
        <LogoMark size={24} />
        <span className="brand__name serif" data-tauri-drag-region>
          {SERIF.brand}
        </span>
      </div>
      <div className="titlebar__fill" data-tauri-drag-region />
      <div className="wincontrols">
        {(update?.state === "available" || update?.state === "downloading") && (
          <button type="button" className="newver" onClick={onUpdate}>
            {update.state === "available" ? `新版本 ${update.release.version}` : `正在下载 ${percent(update)}%`}
          </button>
        )}
        {theme && (
          <button type="button" className="winbtn" aria-label={change} data-tip={change} onClick={() => onTheme?.(other)}>
            <Icon name={other === "light" ? "sun" : "moon"} size={20} />
          </button>
        )}
        <button ref={settingsRef} type="button" className="winbtn" aria-label="设置" data-tip="设置" onClick={onSettings}>
          <Icon name="gear" size={20} />
        </button>
        <button type="button" className="winbtn" aria-label="最小化" data-tip="最小化" onClick={win(api.windowMinimize)}>
          <Icon name="minimize" size={20} />
        </button>
        <button type="button" className="winbtn winbtn--close" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={win(api.windowClose)}>
          <Icon name="close" size={20} />
        </button>
      </div>
    </header>
  );
}

/* ---------------------------------------------------------------- hero */

export function Hero() {
  return (
    <div className="hero">
      <h1 className="hero__title serif">{SERIF.title}</h1>
      <div className="hero__sub" aria-hidden="true">
        <span className="hero__rule" />
        <span className="hero__latin serif">{SERIF.subtitle}</span>
        <span className="hero__rule" />
      </div>
    </div>
  );
}

/* ---------------------------------------------------------------- tabs */

export function ServerTabs({ mode, onChange }: { mode: ServerMode; onChange: (m: ServerMode) => void }) {
  const refs = { official: useRef<HTMLButtonElement>(null), channel: useRef<HTMLButtonElement>(null) };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const next: ServerMode = mode === "official" ? "channel" : "official";
    onChange(next);
    refs[next].current?.focus();
  };
  const tab = (m: ServerMode, label: string) => (
    <button
      ref={refs[m]}
      type="button"
      role="tab"
      id={`tab-${m}`}
      aria-selected={mode === m}
      aria-controls="home-panel"
      tabIndex={mode === m ? 0 : -1}
      className={`tab serif${mode === m ? " is-active" : ""}`}
      onClick={() => onChange(m)}
      onKeyDown={onKey}
    >
      {label}
    </button>
  );
  return (
    <div className="tabs" role="tablist" aria-label="服务器">
      {tab("official", SERIF.tabOfficial)}
      {tab("channel", SERIF.tabChannel)}
    </div>
  );
}

/* ---------------------------------------------------------------- selector */

export interface SelectorProps {
  snapshot: AppSnapshot;
  profiles: Profile[];
  cards: Record<string, string>;
  providers: ProviderInfo[];
  expanded: boolean;
  onOpen: () => void;
}

export const ProfileSelector = forwardRef<HTMLButtonElement, SelectorProps>(function ProfileSelector(
  { snapshot, profiles, cards, providers, expanded, onOpen },
  ref,
) {
  const sel = snapshot.selection;
  const profile = sel.profile_id ? profiles.find((p) => p.id === sel.profile_id) : undefined;
  const card = profile && cards[profile.id];
  let art: React.ReactNode;
  let name: string;
  let sub: string;
  let placeholder = false;
  if (profile) {
    art = <Medallion kind={profile.avatar} image={profile.avatar_image} size={50} />;
    name = profile.remark;
    sub = ownershipLine(profile, providers);
  } else if (sel.mode === "channel" && sel.channel) {
    const info = providers.find((p) => p.provider.kind === "channel" && p.provider.channel === sel.channel);
    art = <MonogramSeal text={info?.monogram ?? "渠"} size={50} />;
    name = channelName(providers, sel.channel);
    sub = "渠道服 · 未关联账号";
  } else if (sel.mode === "channel") {
    art = <CompassMark size={50} />;
    name = SERIF.chooseChannel;
    sub = "选择你的账号所属渠道";
    placeholder = true;
  } else {
    const official = providers.find((p) => p.provider.kind === "official");
    art = <MonogramSeal text={official?.monogram ?? "网"} size={50} />;
    name = SERIF.officialServer;
    sub = profiles.length ? "未选择账号" : "还没有账号档案，可直接登录";
  }
  return (
    <button
      ref={ref}
      type="button"
      className={`selector${card ? " selector--card on-picture" : ""}${placeholder ? " is-placeholder" : ""}${expanded ? " is-open" : ""}`}
      aria-haspopup="dialog"
      aria-expanded={expanded}
      aria-label={`${placeholder ? "" : "当前："}${name}，${sub}。${sel.mode === "channel" && !profile ? "选择渠道" : "切换账号"}`}
      onClick={onOpen}
    >
      {card && <img className="selector__card" src={card} alt="" decoding="sync" draggable={false} />}
      <span className="selector__art">{art}</span>
      <span className="selector__text">
        <MiddleEllipsis className="selector__name" text={name} />
        <span className="selector__sub">{sub}</span>
      </span>
      <Icon name="chevron-down" size={20} className="selector__chev" />
    </button>
  );
});

/* ---------------------------------------------------------------- primary */

export interface PrimaryProps {
  snapshot: AppSnapshot;
  hasProfile: boolean;
  chooserOpen: boolean;
  onAction: (a: UserAction) => void;
}

type PrimaryLook = "ready" | "busy" | "checking" | "disabled";

export function primaryModel(snapshot: AppSnapshot, hasProfile: boolean, chooserOpen: boolean, pending: boolean) {
  const login = snapshot.login;
  const ctx = { phase: login.phase, mode: snapshot.selection.mode, hasProfile };
  let look: PrimaryLook = "ready";
  let label: string;
  let action = login.primary;
  if (snapshot.install.status === "checking") {
    look = "checking";
    label = SERIF.checking;
    action = null;
  } else if (pending || (action === null && isWaitingPhase(login.phase))) {
    look = "busy";
    // Stalled with nothing to press: the game has closed and may reopen by itself.
    const closed = login.phase === "starting_game" && login.stalled && !pending;
    label = closed ? SERIF.waitingForGame : login.phase === "starting_game" ? SERIF.starting : login.phase === "entering" ? SERIF.entering : SERIF.opening;
    action = null;
  } else if (action === "pick_channel" && chooserOpen) {
    look = "disabled";
    label = actionLabel("continue_login", ctx);
    action = null;
  } else if (action === null) {
    look = "disabled";
    label = actionLabel("continue_login", ctx);
  } else {
    label = actionLabel(action, ctx);
  }
  return { look, label, action };
}

export function PrimaryButton({ snapshot, hasProfile, chooserOpen, onAction }: PrimaryProps) {
  const pending = usePending();
  const { look, label, action } = primaryModel(snapshot, hasProfile, chooserOpen, pending);
  const inactive = look !== "ready";
  return (
    <button
      type="button"
      className={`primary primary--${look}`}
      aria-disabled={inactive || undefined}
      aria-busy={look === "busy" || look === "checking" || undefined}
      onClick={() => {
        if (inactive || !action) return;
        onAction(action);
      }}
    >
      <span className={`primary__label${[...label].length > 5 ? " is-long" : ""}`}>{label}</span>
      <Icon name="arrow" size={26} className="primary__arrow" strokeWidth={1.1} />
    </button>
  );
}

/* ---------------------------------------------------------------- notice & signed-out card */

export function LoginNotice({ snapshot, hasProfile, onAction }: { snapshot: AppSnapshot; hasProfile: boolean; onAction: (a: UserAction) => void }) {
  const login = snapshot.login;
  const ctx = { phase: login.phase, mode: snapshot.selection.mode, hasProfile };
  const tone =
    login.phase === "failed" ? "error" : login.stalled ? "warn" : login.phase === "in_game" ? "ok" : login.phase === "cancelled" ? "neutral" : "busy";
  const rest = login.actions.filter((a) => a !== "cancel");
  return (
    <section className={`notice notice--${tone}`} role="status" aria-live="polite">
      <div className="notice__head">
        <p className="notice__msg">{login.message}</p>
        {login.actions.includes("cancel") && (
          <button type="button" className="quiet notice__cancel" onClick={() => onAction("cancel")}>
            {actionLabel("cancel", ctx)}
          </button>
        )}
      </div>
      {login.detail && (
        <p className="notice__detail" title={login.detail}>
          {login.detail}
        </p>
      )}
      {rest.length > 0 && (
        <div className="notice__actions">
          {rest.map((a) => (
            <button key={a} type="button" className="quiet" title={actionHint(a, ctx)} onClick={() => onAction(a)}>
              {actionLabel(a, ctx)}
            </button>
          ))}
          {/* 重新检测 is only offered when the game was not found. */}
          {rest.includes("redetect") && (
            <button type="button" className="quiet" onClick={() => api.openOfficialSite().catch(reportError)}>
              去官网下载
            </button>
          )}
        </div>
      )}
    </section>
  );
}

/** The game is running but waits for a sign-in (signed out, or the sign-in was refused). */
export function SignedOutCard({ snapshot, onAction }: { snapshot: AppSnapshot; onAction: (a: UserAction) => void }) {
  const login = snapshot.login;
  const pending = usePending();
  const ctx = { phase: login.phase, mode: snapshot.selection.mode, hasProfile: !!snapshot.selection.profile_id };
  const secondary = login.actions.filter((a) => a !== login.primary);
  const text = [login.message, login.detail].filter(Boolean).join("");
  return (
    <section className="sealcard" role="alert" aria-labelledby="signed-out-title">
      <div className="sealcard__art">
        <BrokenSealEnvelope width={84} />
      </div>
      <span className="sealcard__sep" aria-hidden="true" />
      <div className="sealcard__body">
        <h2 id="signed-out-title" className="sealcard__title serif">
          {SERIF.signedOutTitle}
        </h2>
        <p className="sealcard__sub" title={text}>
          {text}
        </p>
        <div className="sealcard__actions">
          {login.primary && (
            <button type="button" className="goldbtn" aria-busy={pending || undefined} onClick={() => !pending && onAction(login.primary!)}>
              <span className="serif">{actionLabel(login.primary, ctx)}</span>
            </button>
          )}
          {secondary.map((a) => (
            <button key={a} type="button" className="quiet quiet--lg" onClick={() => onAction(a)}>
              {actionLabel(a, ctx)}
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}

/* ---------------------------------------------------------------- secondary + status */

export function SecondaryActions({ onAdd, onManage, readOnly }: { onAdd: () => void; onManage: () => void; readOnly: boolean }) {
  return (
    <div className="secondary">
      <button type="button" className="secondary__btn" onClick={onAdd} disabled={readOnly} title={readOnly ? "数据为只读，暂不能添加" : undefined}>
        <Icon name="plus" size={14} strokeWidth={1.4} />
        添加账号
      </button>
      <span className="secondary__sep" aria-hidden="true" />
      <button type="button" className="secondary__btn" onClick={onManage}>
        管理账号
      </button>
    </div>
  );
}

export function StatusLine({
  snapshot,
  onDetails,
  onGames,
  gamesRef,
}: {
  snapshot: AppSnapshot;
  onDetails: () => void;
  onGames: () => void;
  gamesRef: React.Ref<HTMLButtonElement>;
}) {
  const { status } = snapshot.install;
  const tone = status === "checking" ? "busy" : snapshot.status_tone;
  const text = snapshot.status_text || (status === "checking" ? "正在检测游戏…" : "");
  return (
    <footer className={`status status--${tone}`} role="status" aria-live="polite">
      <span className="status__dot" aria-hidden="true" />
      <span className="status__text">{text}</span>
      {snapshot.games.length > 0 ? (
        <button ref={gamesRef} type="button" className="status__more" aria-haspopup="dialog" aria-label={SERIF.runningGames} onClick={onGames}>
          查看
        </button>
      ) : (
        status !== "checking" && (
          <button type="button" className="status__more" onClick={onDetails} aria-label="游戏位置详情">
            详情
          </button>
        )
      )}
    </footer>
  );
}

/* ---------------------------------------------------------------- data health */

export function HealthBanner({ health, onOpenData }: { health: DataHealth; onOpenData: () => void }) {
  const [hidden, setHidden] = useState(false);
  if (health.state === "healthy" || hidden) return null;
  let text: string;
  let tone = "warn";
  switch (health.state) {
    case "newer_version":
      text = "账号档案来自更新版本的夜函，现在只能查看。请更新夜函，或恢复以前的备份。";
      break;
    case "recovered_from_corrupt":
      text = "账号档案损坏，已重新建立。可以从备份恢复。";
      break;
    case "migrated":
      tone = "info";
      text = "账号档案已升级，升级前的数据已备份。";
      break;
  }
  return (
    <div className={`health health--${tone}`} role="status">
      <Icon name={tone === "info" ? "info" : "alert"} size={16} className="health__icon" />
      <p className="health__text">{text}</p>
      <button type="button" className="quiet" onClick={onOpenData}>
        查看数据
      </button>
      <button type="button" className="iconbtn iconbtn--sm" aria-label="关闭提示" onClick={() => setHidden(true)}>
        <Icon name="close" size={14} />
      </button>
    </div>
  );
}
