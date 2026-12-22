// The channel login window around the channel's own web page: header and footer always, 夜函's
// own views (form, code to scan, choice) while no web page is shown.
import { useCallback, useEffect, useId, useRef, useState, type FormEvent, type PointerEvent, type ReactNode } from "react";
import { Icon } from "../ui/icons/Icon";
import type { FieldInfo, LinkInfo, Port, QrInfo, ToPage, ViewInfo } from "./protocol";

type Reply = (action: string, values?: [string, string][]) => void;

const TOAST_MS = 4500;

export function Login({ port }: { port: Port }) {
  const [channel, setChannel] = useState("");
  const [view, setView] = useState<ViewInfo>({ kind: "busy", text: "正在打开" });
  // Counts views, so that a new one starts with fresh fields even if it looks the same.
  const [turn, setTurn] = useState(0);
  const [pressed, setPressed] = useState<string | null>(null);
  const [address, setAddress] = useState({ host: "", secure: false, back: false });
  const [loading, setLoading] = useState(false);
  const [toast, setToast] = useState<{ text: string; id: number } | null>(null);
  const cooldowns = useRef(new Map<string, number>());

  useEffect(() => {
    let toasts = 0;
    const stop = port.listen((m: ToPage) => {
      switch (m.t) {
        case "init":
          return setChannel(m.channel);
        case "view":
          if (m.view.kind === "form" && m.view.cooldown) {
            const { action, seconds } = m.view.cooldown;
            cooldowns.current.set(action, Date.now() + seconds * 1000);
          }
          setView(m.view);
          setTurn((n) => n + 1);
          setPressed(null);
          setLoading(m.view.kind === "page");
          return setAddress({ host: "", secure: false, back: false });
        case "address":
          return setAddress(m);
        case "loading":
          return setLoading(m.on);
        case "toast":
          return setToast({ text: m.text, id: ++toasts });
      }
    });
    port.send({ t: "ready" });
    return stop;
  }, [port]);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [toast]);

  const reply: Reply = useCallback(
    (action, values = []) => {
      setPressed(action);
      port.send({ t: "reply", action, values });
    },
    [port],
  );

  const drag = (e: PointerEvent) => {
    if (e.button === 0 && !(e.target as Element).closest("button")) port.send({ t: "drag" });
  };
  const page = view.kind === "page";
  const links = page ? view.links : [];

  return (
    <div className="lw">
      <header className="lw__head" onPointerDown={drag}>
        {page && address.back ? (
          <button type="button" className="iconbtn" aria-label="返回上一页" onClick={() => port.send({ t: "back" })}>
            <Icon name="back" size={20} />
          </button>
        ) : (
          <span className="lw__mark" aria-hidden="true" />
        )}
        <div className="lw__id">
          <h1 className="lw__title">{channel ? `${channel}登录` : "登录"}</h1>
          {page && address.host && (
            <p className={`lw__host${address.secure ? "" : " is-plain"}`}>
              <Lock open={!address.secure} />
              <span className="selectable">{address.host}</span>
              {!address.secure && <span>未加密</span>}
            </p>
          )}
        </div>
        <button type="button" className="winbtn" aria-label="最小化" onClick={() => port.send({ t: "minimize" })}>
          <Icon name="minimize" size={20} />
        </button>
        <button type="button" className="winbtn winbtn--close" aria-label="关闭" onClick={() => port.send({ t: "close" })}>
          <Icon name="close" size={20} />
        </button>
        {loading && <span className="lw__progress" role="progressbar" aria-label="网页正在载入" />}
      </header>

      <main className="lw__body" key={turn}>
        {!page && <Body view={view} pressed={pressed} reply={reply} cooldowns={cooldowns.current} />}
      </main>

      <footer className="lw__foot">
        {links.map((l) => (
          <LinkButton key={l.action} link={l} pressed={pressed} reply={reply} />
        ))}
        <span className="titlebar__fill" />
        <button type="button" className="quiet quiet--dim" onClick={() => port.send({ t: "scan" })}>
          用手机上的游戏扫码
        </button>
        {toast && (
          <p key={toast.id} className="lw__toast" role="status">
            <span>{toast.text}</span>
          </p>
        )}
      </footer>
    </div>
  );
}

function LinkButton({ link, pressed, reply }: { link: LinkInfo; pressed: string | null; reply: Reply }) {
  return (
    <button type="button" className="quiet" disabled={!!pressed} aria-busy={pressed === link.action || undefined} onClick={() => reply(link.action)}>
      {link.label}
    </button>
  );
}

interface BodyProps {
  view: ViewInfo;
  pressed: string | null;
  reply: Reply;
  cooldowns: Map<string, number>;
}

function Body({ view, pressed, reply, cooldowns }: BodyProps) {
  switch (view.kind) {
    case "page":
      return null;
    case "busy":
      return (
        <div className="lv lv--busy" role="status">
          <Ring />
          <p>{view.text}</p>
        </div>
      );
    case "form":
      return <Form view={view} pressed={pressed} reply={reply} cooldowns={cooldowns} />;
    case "choose":
      return (
        <Sheet title={view.title} note={view.note}>
          <ul className="plist lv__options">
            {view.options.map((o, i) => (
              <li key={o.id}>
                <button
                  type="button"
                  className="pitem"
                  autoFocus={i === 0}
                  disabled={!!pressed}
                  onClick={() => reply("choose", [["id", o.id]])}
                >
                  <span className="pitem__text">
                    <span className="pitem__name">{o.label}</span>
                    {o.detail && <span className="pitem__sub">{o.detail}</span>}
                  </span>
                  <Icon name="chevron-right" size={18} className="pitem__go" />
                </button>
              </li>
            ))}
          </ul>
        </Sheet>
      );
    case "qr":
      return (
        <Sheet title={view.title} note={view.note}>
          <Code code={view.code} />
          <div className="lv__links">
            {view.links.map((l) => (
              <LinkButton key={l.action} link={l} pressed={pressed} reply={reply} />
            ))}
          </div>
        </Sheet>
      );
  }
}

function Sheet({ title, note, children }: { title: string; note: string; children: ReactNode }) {
  return (
    <section className="lv">
      <h2 className="lv__title">{title}</h2>
      <div className="panel__rule" aria-hidden="true">
        <i className="lv__gem" />
      </div>
      {note && <p className="lv__note sans">{note}</p>}
      {children}
    </section>
  );
}

function Form({ view, pressed, reply, cooldowns }: BodyProps & { view: Extract<ViewInfo, { kind: "form" }> }) {
  const [values, setValues] = useState(() => Object.fromEntries(view.fields.map((f) => [f.id, f.value])));
  const [missing, setMissing] = useState<string | null>(null);
  const first = view.fields.find((f) => !f.value)?.id ?? view.fields[0]?.id;
  const empty = view.fields.find((f) => f.id === missing);
  const all = () => view.fields.map((f): [string, string] => [f.id, values[f.id] ?? ""]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (pressed) return;
    const next = view.fields.find((f) => !values[f.id]?.trim());
    setMissing(next?.id ?? null);
    if (next) document.getElementsByName(next.id)[0]?.focus();
    else reply("submit", all());
  };

  return (
    <Sheet title={view.title} note={view.note}>
      <form className="lv__form" noValidate onSubmit={submit}>
        {view.fields.map((f) => (
          <FormField
            key={f.id}
            field={f}
            value={values[f.id] ?? ""}
            focus={f.id === first}
            missing={missing === f.id}
            pressed={pressed}
            until={(f.button && cooldowns.get(f.button.action)) || 0}
            onChange={(v) => {
              setValues((old) => ({ ...old, [f.id]: v }));
              if (missing === f.id) setMissing(null);
            }}
            onButton={(action) => reply(action, all())}
          />
        ))}
        <p className="field__error lv__error" role="alert">
          {empty ? `请填写${empty.label}。` : view.error}
        </p>
        <button type="submit" className="goldbtn lv__submit" aria-busy={pressed === "submit" || undefined}>
          <span>{pressed === "submit" ? "正在登录" : view.submit}</span>
        </button>
      </form>
      <div className="lv__links">
        {view.links.map((l) => (
          <LinkButton key={l.action} link={l} pressed={pressed} reply={reply} />
        ))}
      </div>
    </Sheet>
  );
}

function FormField({
  field,
  value,
  focus,
  missing,
  pressed,
  until,
  onChange,
  onButton,
}: {
  field: FieldInfo;
  value: string;
  focus: boolean;
  missing: boolean;
  pressed: string | null;
  until: number;
  onChange: (value: string) => void;
  onButton: (action: string) => void;
}) {
  const id = useId();
  const digits = field.kind === "phone" || field.kind === "code";
  const { button } = field;
  return (
    <div>
      <label className="field__label" htmlFor={id}>
        {field.label}
      </label>
      <div className="lv__row">
        <input
          id={id}
          name={field.id}
          className="input"
          type={field.kind === "password" ? "password" : "text"}
          inputMode={digits ? "numeric" : undefined}
          autoComplete="off"
          spellCheck={false}
          maxLength={field.maxLength}
          value={value}
          autoFocus={focus}
          readOnly={!!pressed}
          aria-invalid={missing || undefined}
          onChange={(e) => onChange(e.target.value)}
        />
        {button && <CodeButton button={button} until={until} pressed={pressed} onClick={() => onButton(button.action)} />}
      </div>
    </div>
  );
}

function CodeButton({ button, until, pressed, onClick }: { button: LinkInfo; until: number; pressed: string | null; onClick: () => void }) {
  const [now, setNow] = useState(Date.now);
  const left = Math.ceil((until - now) / 1000);
  useEffect(() => {
    if (left <= 0) return;
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [left > 0]);
  const waiting = left > 0;
  return (
    <button type="button" className="outlinebtn outlinebtn--sm lv__code" disabled={waiting || !!pressed} aria-busy={pressed === button.action || undefined} onClick={onClick}>
      {waiting ? `${left} 秒后可重发` : button.label}
    </button>
  );
}

function Code({ code }: { code: QrInfo }) {
  if (code.kind === "none") return <p className="field__error">二维码没有生成，请换一种登录方式。</p>;
  return (
    <div className="lv__qr">
      {code.kind === "image" ? (
        <img src={code.src} alt="登录二维码" draggable={false} />
      ) : (
        <svg viewBox={`-3 -3 ${code.width + 6} ${code.width + 6}`} shapeRendering="crispEdges" role="img" aria-label="登录二维码">
          <path d={modules(code.width, code.cells)} fill="currentColor" />
        </svg>
      )}
    </div>
  );
}

/** One horizontal bar per run of dark modules. */
export function modules(width: number, cells: string): string {
  let d = "";
  for (let y = 0; y < width; y++) {
    const row = cells.slice(y * width, (y + 1) * width);
    for (const run of row.matchAll(/1+/g)) d += `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`;
  }
  return d;
}

function Lock({ open }: { open: boolean }) {
  return (
    <svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.1" strokeLinecap="round" aria-label={open ? "未加密" : "已加密"} role="img">
      <rect x="2" y="5.2" width="8" height="5.6" rx="1" />
      <path d={open ? "M4 5.2V3.600a2 2 0 013.800-.9" : "M4 5.200V3.600a2 2 0 014 0v1.600"} />
    </svg>
  );
}

function Ring() {
  return (
    <svg className="lv__ring" width="56" height="56" viewBox="0 0 56 56" fill="none" aria-hidden="true">
      <circle cx="28" cy="28" r="24" stroke="#c9a46a" strokeOpacity=".2" />
      <path d="M28 4a24 24 0 0124 24" stroke="var(--gold-bright)" strokeWidth="1.500" strokeLinecap="round" />
      <path d="M33.500 20.500a9 9 0 100 15 7.200 7.200 0 010-15z" fill="var(--gold-bright)" className="lv__moon" />
    </svg>
  );
}
