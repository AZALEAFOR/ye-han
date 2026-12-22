import { useSyncExternalStore } from "react";

export interface Toast {
  id: number;
  text: string;
  tone: "neutral" | "ok" | "error";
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
  window.setTimeout(() => dismissToast(id), toast.ttl);
  return id;
}

export function dismissToast(id: number) {
  if (!toasts.some((t) => t.id === id)) return;
  toasts = toasts.filter((t) => t.id !== id);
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
