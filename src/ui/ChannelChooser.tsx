// 「选择渠道」: the channels used last as tiles, topped up from the catalog's order, then all of them.
import { useMemo, useRef, useState } from "react";
import type { ChannelId, ProviderInfo } from "../bridge/types";
import { Mono } from "./art/Face";
import { Icon } from "./icons/Icon";
import { searchChannels } from "./search";
import { arrowNav, Sheet } from "./Sheet";
import { closingOf, openProviders, providerTags } from "./text";

const TILES = 6;

function channelOf(p: ProviderInfo): ChannelId | null {
  return p.provider.kind === "channel" ? p.provider.channel : null;
}

export function ChannelChooser({
  open,
  onClose,
  providers,
  recent,
  current,
  onChoose,
  onDetails,
  onClosing,
}: {
  open: boolean;
  onClose: () => void;
  providers: ProviderInfo[];
  recent: ChannelId[];
  current: ChannelId | null;
  onChoose: (c: ChannelId) => void;
  onDetails: (p: ProviderInfo) => void;
  /** How to move away from a channel that ends. */
  onClosing: (p: ProviderInfo) => void;
}) {
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);

  const channels = useMemo(() => openProviders(providers).filter((p) => p.provider.kind === "channel"), [providers]);
  const tiles = useMemo(() => {
    const used = recent.map((c) => channels.find((p) => channelOf(p) === c)).filter((p): p is ProviderInfo => !!p);
    return [...new Set([...used, ...channels])].slice(0, TILES);
  }, [recent, channels]);
  const found = useMemo(() => searchChannels(providers, query), [providers, query]);
  const results = openProviders(found);
  const searching = query.trim().length > 0;

  const close = () => {
    onClose();
    setQuery("");
  };
  const choose = (p: ProviderInfo) => {
    const c = channelOf(p);
    if (!c) return;
    close();
    onChoose(c);
  };

  const list = (items: ProviderInfo[], label: string) => (
    <ul className="group" aria-label={label}>
      {items.map((p) => {
        const c = channelOf(p);
        const tags = providerTags(p);
        const closing = closingOf(p);
        return (
          <li key={p.id} className="pair">
            <button type="button" data-nav className="row" aria-current={c === current || undefined} onClick={() => choose(p)}>
              <Mono text={p.monogram} size={30} />
              <span className="row__text">
                {p.display_name}
                {closing && <span className="row__hint">{closing.day}停运</span>}
              </span>
              {c === current && <Icon name="check" size={18} />}
            </button>
            <button type="button" className="icon icon--sm" aria-label={`${p.display_name}的登录步骤与验证范围${tags.length ? `（${tags.join("、")}）` : ""}`} title="登录步骤" onClick={() => onDetails(p)}>
              <Icon name="info" size={18} />
            </button>
          </li>
        );
      })}
    </ul>
  );

  return (
    <Sheet
      open={open}
      onClose={close}
      title="选择渠道"
      width={480}
      className="chooser"
      initialFocus={searchRef}
      end={
        <button type="button" className="btn btn--sm" onClick={close}>
          取消
        </button>
      }
    >
      <label className="search">
        <Icon name="search" size={16} strokeWidth={1.8} />
        <input
          ref={searchRef}
          type="search"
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
      <div className="sheet__body scrolls" ref={bodyRef} onKeyDown={(e) => arrowNav(e, bodyRef.current, () => searchRef.current?.focus())}>
        {!searching ? (
          <>
            <section className="part">
              <h3 className="part__title">常用渠道</h3>
              <ul className="tiles" aria-label="常用渠道">
                {tiles.map((p) => (
                  <li key={p.id}>
                    <button type="button" data-nav data-cols="3" className="tile" aria-current={channelOf(p) === current || undefined} onClick={() => choose(p)}>
                      <Mono text={p.monogram} size={36} />
                      {p.display_name}
                    </button>
                  </li>
                ))}
              </ul>
            </section>
            <section className="part">
              <h3 className="part__title">全部渠道</h3>
              {list(channels, "全部渠道")}
            </section>
          </>
        ) : results.length > 0 ? (
          list(results, "搜索结果")
        ) : found.length > 0 ? (
          <div className="nobody" role="status">
            <b>{found[0].display_name}渠道服已停运</b>
            <p>不能再登录游戏。把角色转到官服后，添加官服账号即可。</p>
            <button type="button" className="link" onClick={() => onClosing(found[0])}>
              怎么转到官服
            </button>
          </div>
        ) : (
          <div className="nobody" role="status">
            <b>没有找到「{query.trim()}」</b>
            <p>可以试试拼音首字母或英文名，例如 blbl、huawei。</p>
            <button
              type="button"
              className="link"
              onClick={() => {
                setQuery("");
                searchRef.current?.focus();
              }}
            >
              清除搜索
            </button>
          </div>
        )}
      </div>
    </Sheet>
  );
}
