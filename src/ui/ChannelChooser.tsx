// 「选择渠道」: anchored chooser (03-channel.png). Recent (≤6, two columns) then all channels.
// Choosing only updates the selection; it never opens a browser or starts a login.
import { useId, useMemo, useRef, useState, type RefObject } from "react";
import type { ChannelId, ProviderInfo } from "../bridge/types";
import { Icon } from "./icons/Icon";
import { MonogramSeal } from "./icons/Brass";
import { Overlay, arrowNav } from "./Overlay";
import { searchChannels } from "./search";
import { SERIF } from "./serif";
import { providerTags } from "./text";

export interface ChannelChooserProps {
  open: boolean;
  onClose: () => void;
  anchor?: RefObject<HTMLElement | null>;
  providers: ProviderInfo[];
  recent: ChannelId[];
  current: ChannelId | null;
  onChoose: (c: ChannelId) => void;
  onDetails: (p: ProviderInfo) => void;
  /** "popover" next to the selector, or a centred dialog (e.g. from the profile form). */
  variant?: "popover" | "dialog";
}

function channelOf(p: ProviderInfo): ChannelId | null {
  return p.provider.kind === "channel" ? p.provider.channel : null;
}

export function ChannelChooser(props: ChannelChooserProps) {
  const { open, onClose, anchor, providers, recent, current, onChoose, onDetails, variant = "popover" } = props;
  const titleId = useId();
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const allRef = useRef<HTMLDivElement>(null);

  const channels = useMemo(() => providers.filter((p) => p.provider.kind === "channel"), [providers]);
  const recentItems = useMemo(
    () =>
      recent
        .map((c) => channels.find((p) => channelOf(p) === c))
        .filter((p): p is ProviderInfo => !!p)
        .slice(0, 6),
    [recent, channels],
  );
  const results = useMemo(() => searchChannels(providers, query), [providers, query]);
  const searching = query.trim().length > 0;

  const close = () => {
    onClose();
    setQuery("");
  };
  const choose = (p: ProviderInfo) => {
    const c = channelOf(p);
    if (!c) return;
    onChoose(c);
    close();
  };
  const showAll = () => {
    setQuery("");
    requestAnimationFrame(() => {
      allRef.current?.scrollIntoView?.({ block: "start", behavior: "smooth" });
      allRef.current?.querySelector<HTMLElement>("[data-nav]")?.focus({ preventScroll: true });
    });
  };

  const row = (p: ProviderInfo) => {
    const c = channelOf(p);
    const tags = providerTags(p);
    return (
      <li key={p.id} className="crow">
        <button
          type="button"
          data-nav
          data-cols="1"
          className={`citem citem--row${c === current ? " is-current" : ""}`}
          aria-current={c === current || undefined}
          onClick={() => choose(p)}
        >
          <MonogramSeal text={p.monogram} size={28} />
          <span className="citem__name">{p.display_name}</span>
          {c === current && <Icon name="check" size={18} className="citem__check" />}
        </button>
        <button
          type="button"
          className="crow__info"
          aria-label={`${p.display_name}的登录步骤与验证范围${tags.length ? `（${tags.join("、")}）` : ""}`}
          data-tip="步骤与验证范围"
          data-tip-align="end"
          onClick={() => onDetails(p)}
        >
          <Icon name="info" size={16} />
        </button>
      </li>
    );
  };

  return (
    <Overlay
      open={open}
      onClose={close}
      variant={variant}
      anchor={anchor}
      returnFocus={anchor}
      initialFocus={searchRef}
      width={360}
      height={376}
      labelledBy={titleId}
      className="panel chooser"
    >
      <header className="panel__head panel__head--center">
        <h2 id={titleId} className="panel__title serif">
          {SERIF.chooseChannel}
        </h2>
        <button type="button" className="iconbtn panel__close" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={close}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <label className="search">
        <Icon name="search" size={18} className="search__icon" />
        <input
          ref={searchRef}
          type="search"
          className="search__input"
          placeholder="搜索渠道"
          aria-label="搜索渠道"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              bodyRef.current?.querySelector<HTMLElement>("[data-nav]")?.focus();
            } else if (e.key === "Enter" && !e.nativeEvent.isComposing && searching && results.length > 0) {
              e.preventDefault();
              choose(results[0]);
            }
          }}
        />
      </label>
      <div className="panel__body chooser__body" ref={bodyRef} onKeyDown={(e) => arrowNav(e, bodyRef.current, () => searchRef.current?.focus())}>
        {searching ? (
          results.length === 0 ? (
            <div className="empty" role="status">
              <p>没有找到「{query.trim()}」相关的渠道。</p>
              <p className="empty__hint">可以试试拼音首字母或英文名，例如 blbl、xiaomi。</p>
              <div className="empty__actions">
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
                <button type="button" className="quiet" onClick={showAll}>
                  返回全部
                </button>
              </div>
            </div>
          ) : (
            <ul className="clist" aria-label="搜索结果">
              {results.map(row)}
            </ul>
          )
        ) : (
          <>
            {recentItems.length > 0 && (
              <section aria-labelledby={`${titleId}-recent`}>
                <h3 id={`${titleId}-recent`} className="section-label">
                  {SERIF.recentChannels}
                </h3>
                <ul className="cgrid">
                  {recentItems.map((p) => {
                    const c = channelOf(p);
                    return (
                      <li key={p.id}>
                        <button
                          type="button"
                          data-nav
                          data-cols="2"
                          className={`citem citem--tile${c === current ? " is-current" : ""}`}
                          aria-current={c === current || undefined}
                          onClick={() => choose(p)}
                        >
                          <MonogramSeal text={p.monogram} size={30} />
                          <span className="citem__name">{p.display_name}</span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </section>
            )}
            <section ref={allRef} aria-labelledby={`${titleId}-all`}>
              <h3 id={`${titleId}-all`} className="section-label">
                {SERIF.allChannels}
              </h3>
              <ul className="clist">{channels.map(row)}</ul>
            </section>
          </>
        )}
      </div>
      {!searching && recentItems.length > 0 && (
        <footer className="panel__foot panel__foot--rule">
          <button type="button" className="quiet quiet--center serif-ish" onClick={showAll}>
            {SERIF.allChannels}
            <Icon name="arrow" size={20} strokeWidth={1.3} />
          </button>
        </footer>
      )}
    </Overlay>
  );
}
