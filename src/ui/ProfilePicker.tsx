// 「切换账号」: search + list. Choosing only changes the selection — never starts a login.
import { useId, useMemo, useRef, useState, type RefObject } from "react";
import type { GameClient, Profile, ProfileId, ProviderInfo } from "../bridge/types";
import { Icon } from "./icons/Icon";
import { FeatherMark, Medallion, Ornament } from "./icons/Brass";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { Overlay, arrowNav } from "./Overlay";
import { searchProfiles } from "./search";
import { SERIF } from "./serif";
import { ownershipLine } from "./text";

export interface ProfilePickerProps {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  profiles: Profile[];
  providers: ProviderInfo[];
  /** Running clients: marks accounts that are already playing. */
  games: GameClient[];
  currentId: ProfileId | null;
  channelMode: boolean;
  readOnly: boolean;
  onSelect: (p: Profile) => void;
  onAdd: () => void;
  onManage: () => void;
  onPickChannel: () => void;
}

export function ProfilePicker(props: ProfilePickerProps) {
  const { open, onClose, anchor, profiles, providers, games, currentId, channelMode, readOnly, onSelect, onAdd, onManage, onPickChannel } = props;
  const titleId = useId();
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const results = useMemo(() => searchProfiles(profiles, providers, query), [profiles, providers, query]);

  const close = () => {
    onClose();
    setQuery("");
  };

  return (
    <Overlay
      open={open}
      onClose={close}
      variant="popover"
      anchor={anchor}
      returnFocus={anchor}
      initialFocus={searchRef}
      width={360}
      height={488}
      labelledBy={titleId}
      className="panel picker"
    >
      <header className="panel__head panel__head--icon">
        <FeatherMark size={26} />
        <span className="panel__divider" aria-hidden="true" />
        <h2 id={titleId} className="panel__title serif">
          {SERIF.switchAccount}
        </h2>
        <button type="button" className="iconbtn" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={close}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className="panel__rule" aria-hidden="true">
        <Ornament />
      </div>
      <label className="search">
        <Icon name="search" size={18} className="search__icon" />
        <input
          ref={searchRef}
          type="search"
          className="search__input"
          placeholder="搜索账号"
          aria-label="搜索账号"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              listRef.current?.querySelector<HTMLElement>("[data-nav]")?.focus();
            } else if (e.key === "Enter" && !e.nativeEvent.isComposing && results.length > 0 && query) {
              e.preventDefault();
              onSelect(results[0]);
              close();
            }
          }}
        />
      </label>
      <div className="panel__body">
        {profiles.length === 0 ? (
          <p className="empty">还没有账号档案。添加后可以给每个账号写备注，选择时一眼分清。换了电脑的话，在「设置」的「数据」里导入从旧电脑导出的账号。</p>
        ) : results.length === 0 ? (
          <div className="empty">
            <p>没有找到「{query}」。</p>
            <button
              type="button"
              className="quiet"
              onClick={() => {
                setQuery("");
                searchRef.current?.focus();
              }}
            >
              清除搜索
            </button>
          </div>
        ) : (
          <ul ref={listRef} className="plist" aria-label="账号" onKeyDown={(e) => arrowNav(e, listRef.current, () => searchRef.current?.focus())}>
            {results.map((p) => {
              const current = p.id === currentId;
              const playing = games.some((g) => g.profile_id === p.id);
              return (
                <li key={p.id}>
                  <button
                    type="button"
                    data-nav
                    className={`pitem${current ? " is-current" : ""}`}
                    aria-current={current || undefined}
                    onClick={() => {
                      onSelect(p);
                      close();
                    }}
                  >
                    <Medallion kind={p.avatar} image={p.avatar_image} size={42} />
                    <span className="pitem__text">
                      <MiddleEllipsis className="pitem__name" text={p.remark} />
                      <span className="pitem__sub">
                        {ownershipLine(p, providers)}
                        {p.note ? <span className="pitem__note"> · {p.note}</span> : null}
                      </span>
                    </span>
                    {playing && <span className="pitem__live">游戏中</span>}
                    {current && <Icon name="check" size={20} className="pitem__check" aria-label="当前" />}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <footer className="panel__foot">
        {channelMode && (
          <button type="button" className="quiet quiet--center" onClick={onPickChannel}>
            只选择渠道，不关联账号
            <Icon name="chevron-right" size={14} />
          </button>
        )}
        <div className="panel__pair">
          <button type="button" className="outlinebtn" onClick={onAdd} disabled={readOnly}>
            <Icon name="plus" size={16} strokeWidth={1.4} />
            {SERIF.addProfile}
          </button>
          <button
            type="button"
            className="quiet quiet--lg"
            onClick={() => {
              close();
              onManage();
            }}
          >
            {SERIF.manageProfiles}
          </button>
        </div>
      </footer>
    </Overlay>
  );
}
