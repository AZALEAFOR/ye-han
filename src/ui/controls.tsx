// Small form controls styled for the ink/brass theme (no default browser widgets).
import { useRef, type KeyboardEvent, type ReactNode } from "react";

export interface SegOption<T extends string> {
  value: T;
  label: string;
  hint?: string;
}

/** Radio group rendered as a segmented control. Arrow keys move and select. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
  labelledBy,
  invalid,
  disabled,
}: {
  value: T | null;
  options: SegOption<T>[];
  onChange: (v: T) => void;
  label?: string;
  labelledBy?: string;
  invalid?: boolean;
  disabled?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const onKey = (e: KeyboardEvent) => {
    const keys = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];
    if (!keys.includes(e.key)) return;
    e.preventDefault();
    const i = Math.max(0, options.findIndex((o) => o.value === value));
    const d = e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 1;
    const n = options[(i + d + options.length) % options.length];
    onChange(n.value);
    ref.current?.querySelector<HTMLElement>(`[data-value="${n.value}"]`)?.focus();
  };
  return (
    <div ref={ref} className={`seg${invalid ? " is-invalid" : ""}`} role="radiogroup" aria-label={label} aria-labelledby={labelledBy} aria-invalid={invalid || undefined} onKeyDown={onKey}>
      {options.map((o, idx) => {
        const checked = o.value === value;
        const focusable = checked || (value === null && idx === 0);
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            data-value={o.value}
            aria-checked={checked}
            tabIndex={focusable ? 0 : -1}
            disabled={disabled}
            className={`seg__opt${checked ? " is-on" : ""}`}
            onClick={() => onChange(o.value)}
            title={o.hint}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

export function Switch({ checked, onChange, label, hint, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={checked} className="switchrow" onClick={() => onChange(!checked)} disabled={disabled}>
      <span className="switchrow__text">
        <span className="switchrow__label">{label}</span>
        {hint && <span className="switchrow__hint">{hint}</span>}
      </span>
      <span className={`switch${checked ? " is-on" : ""}`} aria-hidden="true">
        <span className="switch__knob" />
      </span>
    </button>
  );
}

export function Field({ label, htmlFor, id, error, hint, children, optional }: { label: string; htmlFor?: string; id?: string; error?: string | null; hint?: string; optional?: boolean; children: ReactNode }) {
  return (
    <div className={`field${error ? " has-error" : ""}`}>
      <div className="field__label" id={id}>
        {htmlFor ? <label htmlFor={htmlFor}>{label}</label> : label}
        {optional && <span className="field__opt">可选</span>}
      </div>
      {children}
      {error ? (
        <p className="field__error" role="alert">
          {error}
        </p>
      ) : hint ? (
        <p className="field__hint">{hint}</p>
      ) : null}
    </div>
  );
}
