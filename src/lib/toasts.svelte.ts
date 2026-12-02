// Notifications in the bottom right corner of the content. At most 4 show, they disappear after 6
// s, but not while the mouse is over them.
export interface ToastData {
  kind?: "ok" | "error";
  header?: string;
  title: string;
  message?: string;
  thumb?: string;
  action?: () => void;
}

export interface Toast extends ToastData {
  id: number;
  leaving: boolean;
}

export const LIFETIME = 6000;
const MAX = 4;
let counter = 0;
/** id of the notification under the mouse (while it is there, none disappears) */
let hovered: number | null = null;

export const toasts = $state({ items: [] as Toast[] });

export function showToast(data: ToastData, hide = false) {
  // with a locked history only the app name shows instead of the video title and image
  if (hide) data = { ...data, title: hideName(), message: "", thumb: "" };
  const toast: Toast = { kind: "ok", ...data, id: ++counter, leaving: false };
  toasts.items.push(toast);
  // the oldest go if there are more than allowed
  const live = toasts.items.filter((x) => !x.leaving);
  for (const old of live.slice(0, Math.max(0, live.length - MAX))) dismiss(old.id);
  setTimeout(() => expire(toast.id), LIFETIME);
}

function expire(id: number) {
  if (hovered !== null && toasts.items.some((x) => x.id === hovered)) {
    setTimeout(() => expire(id), 1000);
    return;
  }
  dismiss(id);
}

let appName = "Vid-Ripper";
export const setToastAppName = (n: string) => (appName = n);
const hideName = () => appName;

export function dismiss(id: number) {
  toasts.items = toasts.items.filter((x) => x.id !== id);
}

export function hover(id: number | null) {
  hovered = id;
}
