// The main window: bar, the wall of accounts, and the login bar at its foot.
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../bridge/api";
import type { AppSnapshot, DataHealth, GameClient, Profile, ProviderInfo, ServerMode, UpdateStatus, UserAction } from "../bridge/types";
import { reportError } from "../state/controller";
import type { Card, Cards } from "../state/store";
import { Face, Mono } from "./art/Face";
import { Poster } from "./art/Poster";
import { Segmented } from "./controls";
import { Icon } from "./icons/Icon";
import { actionLabel, type CardState } from "./labels";
import type { MenuAt } from "./Menu";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { motionReduced } from "./motion";
import { CLIENT_STAGE, providerFor } from "./text";
import type { Theme } from "./theme";
import { percent } from "./UpdateSection";

export type Filter = "all" | ServerMode;

/* ---------------------------------------------------------------- bar */

const win = (fn: () => Promise<void>) => () => void fn().catch(reportError);

export function TopBar({
  children,
  theme,
  onTheme,
  onSettings,
  update,
  onUpdate,
}: {
  children?: ReactNode;
  /** The colours on screen, once they are known. */
  theme?: Theme;
  onTheme?: (t: Theme) => void;
  onSettings?: () => void;
  update?: UpdateStatus;
  onUpdate?: () => void;
}) {
  const other: Theme = theme === "light" ? "dark" : "light";
  const change = `切换到${other === "light" ? "浅色" : "深色"}`;
  return (
    <header className="bar" data-tauri-drag-region>
      <h1 className="bar__name" data-tauri-drag-region>
        夜函
      </h1>
      {children}
      <div className="bar__fill" data-tauri-drag-region />
      {(update?.state === "available" || update?.state === "downloading") && (
        <button type="button" className="btn btn--sm bar__news" onClick={onUpdate}>
          {update.state === "available" ? `新版本 ${update.release.version}` : `正在下载 ${percent(update)}%`}
        </button>
      )}
      {theme && (
        <button type="button" className="icon" aria-label={change} data-tip={change} onClick={() => onTheme?.(other)}>
          <Icon name={other === "light" ? "sun" : "moon"} size={20} />
        </button>
      )}
      {onSettings && (
        <>
          <button type="button" className="icon" aria-label="设置" data-tip="设置" onClick={onSettings}>
            <Icon name="gear" size={20} />
          </button>
          <span className="bar__gap" />
        </>
      )}
      <button type="button" className="icon" aria-label="最小化" data-tip="最小化" onClick={win(api.windowMinimize)}>
        <Icon name="minimize" size={20} />
      </button>
      <button type="button" className="icon" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={win(api.windowClose)}>
        <Icon name="close" size={20} />
      </button>
    </header>
  );
}

export function FilterTabs({ value, onChange }: { value: Filter; onChange: (f: Filter) => void }) {
  return (
    <Segmented
      label="服务器"
      value={value}
      onChange={onChange}
      options={[
        { value: "all", label: "全部" },
        { value: "official", label: "官服" },
        { value: "channel", label: "渠道服" },
      ]}
    />
  );
}

export function SearchBox({ value, onChange, onEnter }: { value: string; onChange: (v: string) => void; onEnter: () => void }) {
  return (
    <label className="search">
      <Icon name="search" size={16} strokeWidth={1.8} />
      <input
        type="search"
        placeholder="搜索账号"
        aria-label="搜索账号"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter" || e.key === "ArrowDown") {
            e.preventDefault();
            onEnter();
          } else if (e.key === "Escape" && value) onChange("");
        }}
      />
    </label>
  );
}

/* ---------------------------------------------------------------- card */

/** What an account looks like: its background or poster, its own round picture if it has one. */
export function CardLook({ kind, card, avatar, name, sub, tone, bare }: { kind: Profile["avatar"]; card: Card | null; avatar: string | null; name: string; sub: string; tone?: CardState["tone"]; /** Only what is in front of a picture. */ bare?: boolean }) {
  return (
    <>
      {!bare && (card ? <img className="card__photo" src={card.image} style={{ objectPosition: `${card.position}% 50%` }} alt="" draggable={false} /> : <Poster kind={kind} />)}
      {(bare || card) && <span className="card__shade" />}
      <span className="card__id">
        {avatar && <img className="card__face" src={avatar} alt="" draggable={false} />}
        <span className="card__text">
          <MiddleEllipsis className="card__name" text={name} />
          <span className="card__sub">
            {tone && <i className={`dot dot--${tone}`} />}
            <span>{sub}</span>
          </span>
        </span>
      </span>
    </>
  );
}

export interface AccountCardProps extends CardState {
  profile: Profile;
  card: Card | null;
  owner: string;
  /** Signed in last: its button stands out. */
  last: boolean;
  menuOpen: boolean;
  onSignIn: (id: string) => void;
  onStop: (id: string) => void;
  onMenu: (id: string, at: MenuAt) => void;
}

export const AccountCard = memo(function AccountCard({ profile, card, owner, last, menuOpen, look, button, text, tone, stop, onSignIn, onStop, onMenu }: AccountCardProps) {
  const { id, remark } = profile;
  const verb = look === "playing" ? "返回游戏" : look === "busy" ? "返回登录窗口" : button;
  const ring = (
    <>
      <svg viewBox="0 0 34 34" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" aria-hidden="true">
        <path d="M17 3a14 14 0 1 1-12 7" />
      </svg>
      {stop && <i />}
    </>
  );
  return (
    <article
      className={`card k-${profile.avatar}${card ? " card--photo" : ""}${last ? " card--last" : ""}`}
      onContextMenu={(e) => {
        e.preventDefault();
        // The menu key gives no place: next to the corner, like the button.
        const box = e.currentTarget.getBoundingClientRect();
        const keys = e.button !== 2;
        onMenu(id, keys ? { x: box.right - 12, y: box.top + 52, end: true, keys } : { x: e.clientX, y: e.clientY });
      }}
    >
      <button type="button" className="card__go" data-nav aria-label={`${verb}「${remark}」，${text ?? owner}`} title={profile.note ?? undefined} onClick={() => onSignIn(id)}>
        <CardLook
          kind={profile.avatar}
          card={card}
          avatar={profile.avatar_image}
          name={remark}
          sub={text ?? owner}
          tone={tone}
        />
        {look !== "busy" && <span className="pill">{button}</span>}
      </button>
      {look === "busy" &&
        (stop ? (
          <button type="button" className="pill ring" data-still aria-label={`取消登录「${remark}」`} onClick={() => onStop(id)}>
            {ring}
          </button>
        ) : (
          <span className="pill ring">{ring}</span>
        ))}
      <button
        type="button"
        className="more"
        data-still
        aria-label={`更多「${remark}」`}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          onMenu(id, { x: box.right, y: box.bottom + 8, end: true, keys: e.detail === 0 });
        }}
      >
        <svg width="16" height="16" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
          <circle cx="4" cy="10" r="1.9" />
          <circle cx="10" cy="10" r="1.9" />
          <circle cx="16" cy="10" r="1.9" />
        </svg>
      </button>
    </article>
  );
});

/** The last place on the wall. */
export function AddCard({ onAdd, onDirect, readOnly }: { onAdd: () => void; onDirect: (at: MenuAt) => void; readOnly: boolean }) {
  return (
    <div className="add">
      <button type="button" className="add__go" data-nav onClick={onAdd} disabled={readOnly} title={readOnly ? "数据为只读，暂不能添加" : undefined}>
        <Icon name="plus" size={26} />
        添加账号
      </button>
      <DirectButton onDirect={onDirect} className="link add__direct" />
    </div>
  );
}

function DirectButton({ onDirect, className }: { onDirect: (at: MenuAt) => void; className: string }) {
  return (
    <button
      type="button"
      className={className}
      aria-haspopup="menu"
      title="不保存成账号，只登录这一次"
      onClick={(e) => {
        const box = e.currentTarget.getBoundingClientRect();
        onDirect({ x: box.left, y: box.bottom + 6, keys: e.detail === 0 });
      }}
    >
      直接登录
    </button>
  );
}

export function Welcome({ onAdd, onDirect, onImport, readOnly }: { onAdd: () => void; onDirect: (at: MenuAt) => void; onImport: () => void; readOnly: boolean }) {
  return (
    <section className="welcome">
      <div className="welcome__art">
        <Poster kind="isle" />
      </div>
      <h2>添加第一个账号</h2>
      <p>每个账号一张卡片，点一下就登录。换了电脑的话，可以导入从旧电脑导出的账号。</p>
      <div className="welcome__do">
        <button type="button" className="btn" onClick={onImport} disabled={readOnly}>
          导入账号
        </button>
        <button type="button" className="btn btn--main" onClick={onAdd} disabled={readOnly}>
          添加账号
        </button>
      </div>
      <DirectButton onDirect={onDirect} className="link" />
    </section>
  );
}

/* ---------------------------------------------------------------- login bar */

/** Which game it is, for the bar and for the list of running games. */
export function describeGame(g: Pick<GameClient, "profile_id" | "provider">, profiles: Profile[], cards: Cards, providers: ProviderInfo[], size = 42): { name: string; art: ReactNode } {
  const p = g.profile_id ? profiles.find((x) => x.id === g.profile_id) : undefined;
  if (p) return { name: p.remark, art: <Face kind={p.avatar} image={p.avatar_image ?? cards[p.id]?.image} size={size} /> };
  if (!g.provider) return { name: "其他方式启动的游戏", art: <Mono text="V" size={size} /> };
  const info = providerFor(providers, g.provider.kind, g.provider.kind === "channel" ? g.provider.channel : null);
  return { name: info?.display_name ?? "直接登录", art: <Mono text={info?.monogram ?? "网"} size={size} /> };
}

interface BarButton {
  label: string;
  run: () => void;
  main?: boolean;
}
export interface BarView {
  tone: "ok" | "busy" | "warn" | "error" | "neutral";
  art: ReactNode;
  name: string;
  text: string;
  /** The one that matters most comes last. */
  buttons: BarButton[];
}

export function barView(
  { snapshot, profiles, cards, providers }: { snapshot: AppSnapshot; profiles: Profile[]; cards: Cards; providers: ProviderInfo[] },
  on: { action: (a: UserAction) => void; focus: (pid: number) => void; games: () => void },
): BarView | null {
  const { login, games, install } = snapshot;
  const acts = (list: UserAction[]) => list.map((a) => ({ label: actionLabel(a, login.phase), run: () => on.action(a) }));
  const all: BarButton[] = games.length > 1 ? [{ label: `全部 ${games.length} 个`, run: on.games }] : [];

  if (login.phase !== "idle") {
    // The wall itself is the way to another account.
    const rest = login.actions.filter((a) => a !== "switch_account" && a !== login.primary);
    const tone = login.phase === "failed" ? "error" : login.stalled || login.phase === "signed_out" ? "warn" : login.phase === "in_game" ? "ok" : login.phase === "cancelled" ? "neutral" : "busy";
    return {
      tone,
      ...describeGame(login, profiles, cards, providers),
      text: [login.message, login.detail].filter(Boolean).join(""),
      // 取消 stays leftmost, away from the main button.
      buttons: [...(login.phase === "in_game" ? all : []), ...acts([...rest].sort((a, b) => Number(b === "cancel") - Number(a === "cancel"))), ...acts(login.primary ? [login.primary] : []).map((b) => ({ ...b, main: true }))],
    };
  }
  if (install.status === "missing" || install.status === "invalid") {
    return {
      tone: "warn",
      art: (
        <span className="face" style={{ width: "2.625rem", height: "2.625rem" }}>
          <Icon name="folder" style={{ width: "1.375rem", height: "1.375rem" }} />
        </span>
      ),
      name: install.status === "missing" ? "没有找到第五人格" : "游戏文件不可用",
      text: install.status === "missing" ? "请选择安装位置，还没安装的话先去官网下载。" : "请重新选择安装位置，或去官网重新下载。",
      buttons: [{ label: "去官网下载", run: () => void api.openOfficialSite().catch(reportError) }, ...acts(["redetect", "choose_install"]).map((b, i) => ({ ...b, main: i === 1 }))],
    };
  }
  if (!games.length) return null;
  if (games.length === 1) {
    const [g] = games;
    return { tone: "ok", ...describeGame(g, profiles, cards, providers), text: CLIENT_STAGE[g.stage], buttons: [{ label: "返回游戏", run: () => on.focus(g.pid), main: true }] };
  }
  const named = games.map((g) => describeGame(g, profiles, cards, providers));
  return { tone: "ok", art: named[0].art, name: `${games.length} 个游戏运行中`, text: named.map((d) => d.name).join("、"), buttons: [{ label: "查看", run: on.games, main: true }] };
}

/** Rises while there is something to say about a login or a running game. */
export function LoginBar({ view }: { view: BarView | null }) {
  // It leaves with what it last showed.
  const [kept, setKept] = useState(view);
  if (view && view !== kept) setKept(view);
  const shown = view ?? kept;
  const box = useRef<HTMLElement>(null);
  const height = useRef(0);
  const text = shown?.text;
  // Another number of lines: grows and shrinks instead of jumping.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const [from, to] = [height.current, el.offsetHeight];
    height.current = to;
    if (!view || !from || from === to || motionReduced() || typeof el.animate !== "function") return;
    el.animate([{ height: `${from}px` }, { height: `${to}px` }], { duration: 380, easing: getComputedStyle(el).getPropertyValue("--spring") || "ease-out" });
  }, [text, view]);
  return (
    <section ref={box} className={`glass now${view ? " is-on" : ""}${shown ? ` now--${shown.tone}` : ""}`} aria-label="当前登录" inert={!view}>
      {shown && (
        <>
          {shown.art}
          <div className="now__text" role="status" aria-live="polite">
            <p className="now__name">{shown.name}</p>
            <p key={shown.text} className="now__msg" title={shown.text}>
              {shown.text}
            </p>
          </div>
          <div className={`now__do${shown.buttons.length > 2 ? " now__do--many" : ""}`}>
            {shown.buttons.map((b) => (
              <button key={b.label} type="button" className={`btn${b.main ? " btn--main" : ""}`} onClick={b.run}>
                {b.label}
              </button>
            ))}
          </div>
        </>
      )}
    </section>
  );
}

/** 「已取消登录。」 needs no answer: it goes by itself, unless the pointer is on it. */
export function usePassing(active: boolean, done: () => void, ms = 4000) {
  const run = useRef(done);
  run.current = done;
  const again = useCallback(() => run.current(), []);
  useEffect(() => {
    if (!active) return;
    let t = 0;
    const wait = () => {
      t = window.setTimeout(() => (document.querySelector(".now:hover, .now:focus-within") ? wait() : again()), ms);
    };
    wait();
    return () => window.clearTimeout(t);
  }, [active, again, ms]);
}

/* ---------------------------------------------------------------- data health */

export function HealthBanner({ health, onOpenData }: { health: DataHealth; onOpenData: () => void }) {
  const [hidden, setHidden] = useState(false);
  if (health.state === "healthy" || hidden) return null;
  const text = {
    newer_version: "账号档案来自更新版本的夜函，现在只能查看。请更新夜函，或恢复以前的备份。",
    recovered_from_corrupt: "账号档案损坏，已重新建立。可以从备份恢复。",
    migrated: "账号档案已升级，升级前的数据已备份。",
  }[health.state];
  const info = health.state === "migrated";
  return (
    <div className={`health${info ? " health--info" : ""}`} role="status">
      <Icon name={info ? "info" : "alert"} size={20} />
      <p className="health__text">{text}</p>
      <button type="button" className="btn btn--sm" onClick={onOpenData}>
        查看数据
      </button>
      <button type="button" className="icon icon--sm" aria-label="关闭提示" onClick={() => setHidden(true)}>
        <Icon name="close" size={16} />
      </button>
    </div>
  );
}
