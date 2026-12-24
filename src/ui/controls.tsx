// Segmented control, switch, grouped rows and form fields.
import { useRef, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";

export interface SegOption<T extends string> {
  value: T;
  label: string;
}

/** Radio group with a thumb that glides to the choice. Arrow keys move and select. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
  labelledBy,
  invalid,
}: {
  value: T | null;
  options: SegOption<T>[];
  onChange: (v: T) => void;
  label?: string;
  labelledBy?: string;
  invalid?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const at = options.findIndex((o) => o.value === value);
  const onKey = (e: KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const n = options[(Math.max(0, at) + step + options.length) % options.length];
    onChange(n.value);
    ref.current?.querySelector<HTMLElement>(`[data-value="${n.value}"]`)?.focus();
  };
  return (
    <div
      ref={ref}
      className={`seg${invalid ? " is-invalid" : ""}`}
      role="radiogroup"
      aria-label={label}
      aria-labelledby={labelledBy}
      aria-invalid={invalid || undefined}
      style={{ "--n": options.length, "--i": Math.max(0, at) } as CSSProperties}
      onKeyDown={onKey}
    >
      {at >= 0 && <span className="seg__thumb" />}
      {options.map((o, i) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          data-value={o.value}
          aria-checked={i === at}
          tabIndex={i === Math.max(0, at) ? 0 : -1}
          className="seg__opt"
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** A whole row that is a switch. */
export function Switch({ checked, onChange, label, hint, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={checked} className="row" onClick={() => onChange(!checked)} disabled={disabled}>
      <span className="row__text">
        <span className="row__label">{label}</span>
        {hint && <span className="row__hint">{hint}</span>}
      </span>
      <span className={`switch${checked ? " is-on" : ""}`} aria-hidden="true">
        <span className="switch__knob" />
      </span>
    </button>
  );
}

/** A titled group of rows. */
export function Part({ title, id, section, note, children, bare }: { title: string; id: string; section?: string; note?: ReactNode; children: ReactNode; bare?: boolean }) {
  return (
    <section className="part" data-section={section} aria-labelledby={id}>
      <h3 id={id} className="part__title">
        {title}
      </h3>
      {bare ? children : <div className="group">{children}</div>}
      {note && <p className="part__note hint">{note}</p>}
    </section>
  );
}

export function Field({ label, htmlFor, id, error, optional, children }: { label: string; htmlFor?: string; id?: string; error?: string | null; optional?: boolean; children: ReactNode }) {
  return (
    <div className={`field${error ? " has-error" : ""}`}>
      <div className="field__label" id={id}>
        {htmlFor ? <label htmlFor={htmlFor}>{label}</label> : label}
        {optional && <span className="field__opt">可选</span>}
      </div>
      {children}
      {error && (
        <p className="problem" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
