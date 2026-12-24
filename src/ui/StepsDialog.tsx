// How signing in works with one provider: steps, limits, and how far each part has been verified.
import { useState } from "react";
import type { CapabilityLevel, ProviderInfo } from "../bridge/types";
import { Mono } from "./art/Face";
import { Sheet } from "./Sheet";
import { applicabilityText, CAPABILITY_KIND_LABEL, CAPABILITY_LEVEL_LABEL, providerTags, ROUTE_LABEL } from "./text";

const LEVEL_TONE: Record<CapabilityLevel, string> = { direct: "ok", user_action: "info", unverified: "off", unavailable: "off" };

export function StepsDialog({ provider, onClose }: { provider: ProviderInfo | null; onClose: () => void }) {
  // Stays while the sheet leaves.
  const [p, setP] = useState(provider);
  if (provider && provider !== p) setP(provider);
  return (
    <Sheet open={!!provider} onClose={onClose} title="登录步骤" width={600} className="steps">
      {p && (
        <div className="sheet__body scrolls">
          <div className="steps__who">
            <Mono text={p.monogram} size={44} />
            <div>
              <b>
                {p.display_name}
                {providerTags(p).map((t) => (
                  <span key={t} className="tag">
                    {t}
                  </span>
                ))}
              </b>
              <p className="hint">{ROUTE_LABEL[p.route]}</p>
            </div>
          </div>
          <ol className="group part">
            {p.guide.map((g, i) => (
              <li key={i} className="row">
                <span className="steps__n" aria-hidden="true">
                  {i + 1}
                </span>
                <span className="row__text">
                  {g.title}
                  <span className="row__hint">{g.detail}</span>
                </span>
              </li>
            ))}
          </ol>
          <section className="part">
            <h3 className="part__title">夜函能做到哪一步</h3>
            <ul className="group">
              {p.capabilities.map((c) => (
                <li key={c.kind} className="row">
                  <span className="row__text">
                    {CAPABILITY_KIND_LABEL[c.kind]}
                    <span className="row__hint">{c.evidence}</span>
                  </span>
                  <span className={`row__value level--${LEVEL_TONE[c.level]}`}>{CAPABILITY_LEVEL_LABEL[c.level]}</span>
                </li>
              ))}
            </ul>
          </section>
          {p.limitations.length > 0 && (
            <section className="part">
              <h3 className="part__title">限制</h3>
              <ul className="group">
                {p.limitations.map((l, i) => (
                  <li key={i} className="row">
                    {l}
                  </li>
                ))}
              </ul>
            </section>
          )}
          {/* What a confirmed channel rests on is a file name: nothing a player could use. */}
          {p.applicability.state !== "confirmed" && (
            <section className="part">
              <h3 className="part__title">适用范围</h3>
              <p className="part__note hint">{applicabilityText(p.applicability)}</p>
            </section>
          )}
        </div>
      )}
    </Sheet>
  );
}
