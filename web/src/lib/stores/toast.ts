import { writable } from 'svelte/store';

export type ToastKind = 'info' | 'success' | 'warning' | 'error';

export interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}

const store = writable<ToastItem[]>([]);
let seq = 0;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export const toasts = { subscribe: store.subscribe };

export function dismissToast(id: number): void {
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }
  store.update((items) => items.filter((item) => item.id !== id));
}

export function pushToast(message: string, kind: ToastKind = 'info', ttl = 3200): number {
  const id = ++seq;
  store.update((items) => [...items.slice(-3), { id, kind, message }]);
  if (ttl > 0) {
    timers.set(
      id,
      setTimeout(() => dismissToast(id), ttl)
    );
  }
  return id;
}
