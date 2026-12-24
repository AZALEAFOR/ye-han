import { dismissToast, useToasts } from "../state/toasts";
import { Icon } from "./icons/Icon";

export function Toasts() {
  const toasts = useToasts();
  return (
    <div className="toasts" aria-live="polite" aria-relevant="additions">
      {toasts.map((t) => (
        <div key={t.id} className={`glass toast toast--${t.tone}`} role={t.tone === "error" ? "alert" : "status"}>
          {t.tone !== "neutral" && <i className={`dot dot--${t.tone}`} />}
          <span className="toast__text">{t.text}</span>
          {t.action && (
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => {
                t.action!.run();
                dismissToast(t.id);
              }}
            >
              {t.action.label}
            </button>
          )}
          <button type="button" className="icon icon--sm" aria-label="关闭提示" onClick={() => dismissToast(t.id)}>
            <Icon name="close" size={16} />
          </button>
        </div>
      ))}
    </div>
  );
}
