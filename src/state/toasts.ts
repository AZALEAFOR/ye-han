import { useSyncExternalStore } from "react";

export interface Toast {
  id: number;
  text: string;
  tone: "neutral" | "ok" | "warn" | "error";
  action?: { label: string; run: () => void };
  ttl: number;
}

let toasts: Toast[] = [];
let seq = 1;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export function showToast(t: Omit<Toast, "id" | "ttl"> & { ttl?: number }): number {
  const id = seq++;
  const toast: Toast = { ttl: t.action ? 8000 : 4000, ...t, id };
  toasts = [...toasts.slice(-2), toast];
  emit();
  expire(id, toast.ttl);
  return id;
}

/** Nobody has read a toast that ran out while the window was hidden: it starts over. */
function expire(id: number, ttl: number) {
  window.setTimeout(() => {
    if (!document.hidden) return dismissToast(id);
    document.addEventListener("visibilitychange", () => expire(id, ttl), { once: true });
  }, ttl);
}

export function dismissToast(id: number) {
  if (!toasts.some((t) => t.id === id)) return;
  toasts = toasts.filter((t) => t.id !== id);
  emit();
}

/** A new layer opens: confirmations already read must not cover its buttons. Errors and
 *  offers to undo stay. */
export function dismissPassingToasts() {
  const kept = toasts.filter((t) => t.action || t.tone === "error");
  if (kept.length === toasts.length) return;
  toasts = kept;
  emit();
}

export function useToasts(): Toast[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => toasts,
  );
}
