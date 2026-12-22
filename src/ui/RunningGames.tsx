// 「运行中的游戏」: every open client (多开). Choosing one brings its window to the front.
import { useEffect, useId, useState, type RefObject } from "react";
import { api } from "../bridge/api";
import type { GameClient, Profile, ProviderInfo } from "../bridge/types";
import { reportError } from "../state/controller";
import { Icon } from "./icons/Icon";
import { FeatherMark, LogoMark, Medallion, MonogramSeal, Ornament } from "./icons/Brass";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { Overlay, arrowNav } from "./Overlay";
import { SERIF } from "./serif";
import { CLIENT_STAGE, formatRunning, providerFor } from "./text";

function describe(g: GameClient, profiles: Profile[], providers: ProviderInfo[]) {
  const profile = g.profile_id ? profiles.find((p) => p.id === g.profile_id) : undefined;
  if (profile) return { name: profile.remark, art: <Medallion kind={profile.avatar} image={profile.avatar_image} size={42} /> };
  if (!g.provider) return { name: "其他方式启动的游戏", art: <LogoMark size={36} /> };
  const channel = g.provider.kind === "channel" ? g.provider.channel : null;
  const info = providerFor(providers, g.provider.kind, channel);
  return { name: `${info?.display_name ?? "游戏"}（未关联账号）`, art: <MonogramSeal text={info?.monogram ?? "网"} size={42} /> };
}

export function RunningGames({
  open,
  onClose,
  anchor,
  returnFocus,
  games,
  profiles,
  providers,
}: {
  open: boolean;
  onClose: () => void;
  /** Where the panel stands (same place as the account picker). */
  anchor: RefObject<HTMLElement | null>;
  returnFocus: RefObject<HTMLElement | null>;
  games: GameClient[];
  profiles: Profile[];
  providers: ProviderInfo[];
}) {
  const titleId = useId();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!open) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(t);
  }, [open]);
  // The last client was closed: nothing left to choose.
  useEffect(() => {
    if (open && games.length === 0) onClose();
  }, [open, games.length, onClose]);

  return (
    <Overlay open={open} onClose={onClose} variant="popover" anchor={anchor} returnFocus={returnFocus} width={360} height={Math.min(472, 132 + 70 * games.length)} labelledBy={titleId} className="panel picker">
      <header className="panel__head panel__head--icon">
        <FeatherMark size={26} />
        <span className="panel__divider" aria-hidden="true" />
        <h2 id={titleId} className="panel__title serif">
          {SERIF.runningGames}
        </h2>
        <button type="button" className="iconbtn" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className="panel__rule" aria-hidden="true">
        <Ornament />
      </div>
      <div className="panel__body">
        <ul className="plist" aria-label="运行中的游戏" onKeyDown={(e) => arrowNav(e, e.currentTarget)}>
          {games.map((g) => {
            const d = describe(g, profiles, providers);
            return (
              <li key={g.pid}>
                <button
                  type="button"
                  data-nav
                  className="pitem"
                  title="切换到这个游戏窗口"
                  onClick={() => {
                    onClose();
                    api.focusClient(g.pid).catch(reportError);
                  }}
                >
                  <span className="pitem__art">{d.art}</span>
                  <span className="pitem__text">
                    <MiddleEllipsis className="pitem__name" text={d.name} />
                    <span className="pitem__sub">
                      {CLIENT_STAGE[g.stage]}
                      <span className="pitem__note"> · {formatRunning(g.since, now)}</span>
                    </span>
                  </span>
                  <Icon name="chevron-right" size={16} className="pitem__go" />
                </button>
              </li>
            );
          })}
        </ul>
      </div>
      <footer className="panel__foot">
        <p className="panel__hint">想再开一个：选择另一个账号，再点「继续登录」。</p>
      </footer>
    </Overlay>
  );
}
