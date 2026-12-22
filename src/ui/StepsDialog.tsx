// Provider guide: steps, limitations and capability levels with evidence. Honest, calm.
import { useId } from "react";
import type { CapabilityLevel, ProviderInfo } from "../bridge/types";
import { Icon } from "./icons/Icon";
import { MonogramSeal } from "./icons/Brass";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
import { CAPABILITY_KIND_LABEL, CAPABILITY_LEVEL_LABEL, ROUTE_LABEL, applicabilityText, providerTags } from "./text";

const LEVEL_TONE: Record<CapabilityLevel, string> = { direct: "ok", user_action: "info", unverified: "muted", unavailable: "off" };

export function StepsDialog({ provider, onClose }: { provider: ProviderInfo | null; onClose: () => void }) {
  const titleId = useId();
  const p = provider;
  return (
    <Overlay open={!!p} onClose={onClose} variant="dialog" width={520} height={560} labelledBy={titleId} className="panel steps">
      {p && (
        <>
          <header className="panel__head panel__head--icon">
            <MonogramSeal text={p.monogram} size={30} />
            <span className="panel__divider" aria-hidden="true" />
            <div className="steps__heading">
              <h2 id={titleId} className="panel__title serif">
                {SERIF.steps}
              </h2>
              <p className="steps__provider">
                {p.display_name}
                {providerTags(p).map((t) => (
                  <span key={t} className="tag">
                    {t}
                  </span>
                ))}
              </p>
            </div>
            <button type="button" className="iconbtn" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={onClose}>
              <Icon name="close" size={18} />
            </button>
          </header>
          <div className="panel__body steps__body">
            <p className="steps__route">{ROUTE_LABEL[p.route]}</p>
            <ol className="guide">
              {p.guide.map((g, i) => (
                <li key={i}>
                  <span className="guide__n serif" aria-hidden="true">
                    {i + 1}
                  </span>
                  <div>
                    <p className="guide__title">{g.title}</p>
                    <p className="guide__detail">{g.detail}</p>
                  </div>
                </li>
              ))}
            </ol>

            <h3 className="section-label">夜函能做到哪一步</h3>
            <ul className="caps">
              {p.capabilities.map((c) => (
                <li key={c.kind} className="caps__row">
                  <span className="caps__kind">{CAPABILITY_KIND_LABEL[c.kind]}</span>
                  <span className={`level level--${LEVEL_TONE[c.level]}`}>{CAPABILITY_LEVEL_LABEL[c.level]}</span>
                  <span className="caps__evidence">{c.evidence}</span>
                </li>
              ))}
            </ul>

            {p.limitations.length > 0 && (
              <>
                <h3 className="section-label">限制</h3>
                <ul className="limits">
                  {p.limitations.map((l, i) => (
                    <li key={i}>{l}</li>
                  ))}
                </ul>
              </>
            )}
            {/* What a confirmed channel rests on is a file name: nothing a player could use. */}
            {p.applicability.state !== "confirmed" && (
              <>
                <h3 className="section-label">适用范围</h3>
                <p className="steps__note">{applicabilityText(p.applicability)}</p>
              </>
            )}
          </div>
        </>
      )}
    </Overlay>
  );
}
