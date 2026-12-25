// A channel that NetEase ends, or has ended: what that means and how to keep the character.
import { useState } from "react";
import { api } from "../bridge/api";
import type { ProviderInfo } from "../bridge/types";
import { reportError } from "../state/controller";
import { Mono } from "./art/Face";
import { Sheet } from "./Sheet";
import { closingOf } from "./text";

export interface ClosingAsk {
  provider: ProviderInfo;
  /** Sign in all the same: the end may have been put off. */
  signIn?: () => void;
}

export function ClosingSheet({ ask, onClose }: { ask: ClosingAsk | null; onClose: () => void }) {
  // Stays while the sheet leaves.
  const [shown, setShown] = useState(ask);
  if (ask && ask !== shown) setShown(ask);
  const p = shown?.provider;
  const c = closingOf(p);
  const channel = p?.provider.kind === "channel" ? p.provider.channel : null;
  if (!p || !c || !channel) return null;
  const steps = [
    { title: "准备一个网易账号", detail: "手机号或网易邮箱都可以，但不能登录过第五人格。" },
    { title: "找回角色", detail: `${c.recover}角色、回声、线索、战绩和好友都会保留。` },
    // A login made by scanning lies where the one of the official server would be looked for.
    { title: "改成官服", detail: "已有卡片的，打开「编辑账号」，先清除保存的登录，再把服务器改成官服，头像和背景都不变。没有的，添加一个官服账号。" },
  ];
  return (
    <Sheet
      open={!!ask}
      onClose={onClose}
      title={`${p.display_name}渠道服${c.over ? "已停运" : "即将停运"}`}
      kind="card"
      width={520}
      className="steps"
      start={
        <button type="button" className="btn btn--sm" onClick={onClose}>
          关闭
        </button>
      }
      end={
        <button type="button" className="btn btn--main btn--sm" onClick={() => void api.openClosingPage(channel).catch(reportError)}>
          官方说明
        </button>
      }
    >
      <div className="sheet__body scrolls">
        <div className="steps__who">
          <Mono text={p.monogram} size={44} />
          <p>{c.over ? `网易已在 ${c.day}停止第五人格的${p.display_name}渠道服，不能再登录游戏。` : `网易将在 ${c.day}停止第五人格的${p.display_name}渠道服，之后不能再登录游戏。请尽快转到官服。`}</p>
        </div>
        <section className="part">
          <h3 className="part__title">把角色转到官服</h3>
          <ol className="group">
            {steps.map((s, i) => (
              <li key={s.title} className="row">
                <span className="steps__n" aria-hidden="true">
                  {i + 1}
                </span>
                <span className="row__text">
                  {s.title}
                  <span className="row__hint">{s.detail}</span>
                </span>
              </li>
            ))}
          </ol>
          {c.note && <p className="part__note hint">{c.note}</p>}
        </section>
        {shown.signIn && (
          <button
            type="button"
            className="link"
            onClick={() => {
              onClose();
              shown.signIn?.();
            }}
          >
            仍要登录
          </button>
        )}
      </div>
    </Sheet>
  );
}
