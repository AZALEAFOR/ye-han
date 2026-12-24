// 「运行中的游戏」: every open client (多开). Choosing one brings its window to the front.
import { useEffect, useState } from "react";
import { api } from "../bridge/api";
import type { GameClient, Profile, ProviderInfo } from "../bridge/types";
import { reportError } from "../state/controller";
import type { Cards } from "../state/store";
import { describeGame } from "./Home";
import { Icon } from "./icons/Icon";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { arrowNav, Sheet } from "./Sheet";
import { CLIENT_STAGE, formatRunning } from "./text";

export function RunningGames({ open, onClose, games, profiles, cards, providers }: { open: boolean; onClose: () => void; games: GameClient[]; profiles: Profile[]; cards: Cards; providers: ProviderInfo[] }) {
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
    <Sheet open={open} onClose={onClose} title="运行中的游戏" kind="card" width={440}>
      <div className="sheet__body scrolls">
        <ul className="group" aria-label="运行中的游戏" onKeyDown={(e) => arrowNav(e, e.currentTarget)}>
          {games.map((g) => {
            const d = describeGame(g, profiles, cards, providers, 40);
            return (
              <li key={g.pid}>
                <button
                  type="button"
                  data-nav
                  className="row"
                  onClick={() => {
                    onClose();
                    api.focusClient(g.pid).catch(reportError);
                  }}
                >
                  {d.art}
                  <span className="row__text">
                    <MiddleEllipsis text={d.name} />
                    <span className="row__hint">
                      {CLIENT_STAGE[g.stage]} · {formatRunning(g.since, now)}
                    </span>
                  </span>
                  <Icon name="chevron-right" size={16} />
                </button>
              </li>
            );
          })}
        </ul>
        <p className="part__note hint">想再开一个：在墙上点另一个账号。</p>
      </div>
    </Sheet>
  );
}
