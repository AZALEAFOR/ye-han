// 「管理账号」: reorder (buttons, Alt+↑/↓, drag), edit, remove with undo, restore recent removals.
import { useEffect, useId, useState } from "react";
import { api } from "../bridge/api";
import type { Profile, ProviderInfo } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { Icon } from "./icons/Icon";
import { Medallion } from "./icons/Brass";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
import { ownershipLine } from "./text";

export function ManageProfiles({
  open,
  onClose,
  profiles,
  providers,
  currentId,
  readOnly,
  onEdit,
  onAdd,
  onSelect,
}: {
  open: boolean;
  onClose: () => void;
  profiles: Profile[];
  providers: ProviderInfo[];
  currentId: string | null;
  readOnly: boolean;
  onEdit: (p: Profile) => void;
  onAdd: () => void;
  onSelect: (p: Profile) => void;
}) {
  const titleId = useId();
  const [order, setOrder] = useState<Profile[]>(profiles);
  const [removed, setRemoved] = useState<Profile[]>([]);
  const [dragId, setDragId] = useState<string | null>(null);
  const [announce, setAnnounce] = useState("");

  useEffect(() => setOrder(profiles), [profiles]);
  const loadRemoved = () => api.listRemovedProfiles().then(setRemoved).catch(() => setRemoved([]));
  useEffect(() => {
    if (open) void loadRemoved();
  }, [open, profiles]);

  const commit = async (next: Profile[], moved?: Profile) => {
    const prev = order;
    setOrder(next);
    if (moved) setAnnounce(`「${moved.remark}」移到第 ${next.indexOf(moved) + 1} 位`);
    try {
      await api.reorderProfiles(next.map((p) => p.id));
    } catch (e) {
      setOrder(prev);
      reportError(e);
    }
  };

  const button = (kind: "up" | "down" | "remove", id: string) => document.getElementById(`${kind}-${id}`) as HTMLButtonElement | null;

  const move = (p: Profile, d: number, refocus = false) => {
    const i = order.indexOf(p);
    const j = i + d;
    if (j < 0 || j >= order.length) return;
    const next = [...order];
    next.splice(i, 1);
    next.splice(j, 0, p);
    void commit(next, p);
    if (!refocus) return;
    // At either end of the list the pressed button is disabled: go on with the other one.
    requestAnimationFrame(() => {
      const [same, other] = d < 0 ? [button("up", p.id), button("down", p.id)] : [button("down", p.id), button("up", p.id)];
      (same?.disabled ? other : same)?.focus();
    });
  };

  const remove = async (p: Profile) => {
    const place = order.findIndex((x) => x.id === p.id);
    const wasCurrent = p.id === currentId;
    // Undo means as if nothing had happened: same place in the list, same selection.
    const undo = async () => {
      const back = await api.restoreProfile(p.id);
      const ids = (await api.listProfiles()).map((x) => x.id).filter((id) => id !== p.id);
      ids.splice(place, 0, p.id);
      await api.reorderProfiles(ids);
      if (wasCurrent) onSelect(back);
      await loadRemoved();
    };
    try {
      await api.removeProfile(p.id);
      const near = order[place + 1] ?? order[place - 1];
      const focused = document.activeElement;
      if (near && (focused === document.body || focused === button("remove", p.id))) button("remove", near.id)?.focus();
      void loadRemoved();
      showToast({
        text: `已移除「${p.remark}」，可撤销`,
        tone: "neutral",
        action: {
          label: "撤销",
          run: () => void undo().catch(reportError),
        },
      });
    } catch (e) {
      reportError(e);
    }
  };

  const restore = async (p: Profile) => {
    try {
      await api.restoreProfile(p.id);
      showToast({ text: `已恢复「${p.remark}」。`, tone: "ok" });
      void loadRemoved();
    } catch (e) {
      reportError(e);
    }
  };

  return (
    <Overlay open={open} onClose={onClose} variant="sheet" width={460} labelledBy={titleId} className="sheet manage">
      <header className="sheet__head">
        <h2 id={titleId} className="sheet__title serif">
          {SERIF.manageProfiles}
        </h2>
        <button type="button" className="iconbtn" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className="sheet__body">
        <p className="sheet__lead">移除只影响本机：30 天内可以恢复，之后连同保存的登录一起删除，真实账号不受影响。拖动或用上移、下移调整顺序。</p>
        {order.length === 0 ? (
          <p className="empty">还没有账号档案。</p>
        ) : (
          <ol className="mlist" aria-label="账号顺序">
            {order.map((p, i) => (
              <li
                key={p.id}
                className={`mrow${dragId === p.id ? " is-dragging" : ""}`}
                draggable={!readOnly}
                onDragStart={(e) => {
                  setDragId(p.id);
                  e.dataTransfer.effectAllowed = "move";
                  e.dataTransfer.setData("text/plain", p.id);
                }}
                onDragOver={(e) => {
                  if (!dragId || dragId === p.id) return;
                  e.preventDefault();
                  const from = order.findIndex((x) => x.id === dragId);
                  if (from < 0) return;
                  const next = [...order];
                  const [m] = next.splice(from, 1);
                  next.splice(i, 0, m);
                  setOrder(next);
                }}
                onDrop={(e) => e.preventDefault()}
                onDragEnd={() => {
                  if (dragId) {
                    const moved = order.find((x) => x.id === dragId);
                    void commit(order, moved);
                  }
                  setDragId(null);
                }}
                onKeyDown={(e) => {
                  if (!e.altKey || readOnly) return;
                  if (e.key === "ArrowUp") {
                    e.preventDefault();
                    move(p, -1);
                  } else if (e.key === "ArrowDown") {
                    e.preventDefault();
                    move(p, 1);
                  }
                }}
              >
                <span className="mrow__grip" aria-hidden="true">
                  <Icon name="grip" size={18} />
                </span>
                <Medallion kind={p.avatar} size={36} />
                <span className="mrow__text">
                  <MiddleEllipsis className="mrow__name" text={p.remark} />
                  <span className="mrow__sub">{ownershipLine(p, providers)}</span>
                </span>
                <span className="mrow__tools">
                  <button type="button" id={`up-${p.id}`} className="iconbtn iconbtn--sm" aria-label={`上移「${p.remark}」`} data-tip="上移" disabled={readOnly || i === 0} onClick={() => move(p, -1, true)}>
                    <Icon name="chevron-up" size={16} />
                  </button>
                  <button type="button" id={`down-${p.id}`} className="iconbtn iconbtn--sm" aria-label={`下移「${p.remark}」`} data-tip="下移" disabled={readOnly || i === order.length - 1} onClick={() => move(p, 1, true)}>
                    <Icon name="chevron-down" size={16} />
                  </button>
                  <button type="button" className="iconbtn iconbtn--sm" aria-label={`编辑「${p.remark}」`} data-tip="编辑" disabled={readOnly} onClick={() => onEdit(p)}>
                    <Icon name="edit" size={16} />
                  </button>
                  <button type="button" id={`remove-${p.id}`} className="iconbtn iconbtn--sm iconbtn--danger" aria-label={`移除「${p.remark}」`} data-tip="移除" data-tip-align="end" disabled={readOnly} onClick={() => remove(p)}>
                    <Icon name="remove" size={16} />
                  </button>
                </span>
              </li>
            ))}
          </ol>
        )}
        <button type="button" className="outlinebtn" onClick={onAdd} disabled={readOnly}>
          <Icon name="plus" size={16} strokeWidth={1.4} />
          {SERIF.addProfile}
        </button>

        {removed.length > 0 && (
          <section className="removed" aria-labelledby={`${titleId}-rm`}>
            <h3 id={`${titleId}-rm`} className="section-label">
              {SERIF.recentlyRemoved}
            </h3>
            <ul className="mlist mlist--removed">
              {removed.map((p) => (
                <li key={p.id} className="mrow mrow--removed">
                  <Medallion kind={p.avatar} size={30} />
                  <span className="mrow__text">
                    <MiddleEllipsis className="mrow__name" text={p.remark} />
                    <span className="mrow__sub">{ownershipLine(p, providers)}</span>
                  </span>
                  <button type="button" className="quiet" onClick={() => restore(p)} disabled={readOnly}>
                    <Icon name="undo" size={15} />
                    恢复
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        <p className="sr-only" aria-live="polite">
          {announce}
        </p>
      </div>
    </Overlay>
  );
}
