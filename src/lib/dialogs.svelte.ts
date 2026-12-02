// Dialogs in one place. The caller can await the answer: `if (await confirm(...))`. One dialog
// shows at a time; a new question meanwhile waits in a queue and appears after the previous one
// closes (so no answer is lost).
import { t } from "./i18n";

export interface DialogState {
  kind: "message" | "confirm";
  heading: string;
  message: string;
  yes: string;
  no: string;
  danger: boolean;
  /** "error": red title */
  tone: string;
  resolve: (v: boolean) => void;
}

export const dialogs = $state({ queue: [] as DialogState[] });

/** The dialog showing now (the head of the queue). */
export const currentDialog = () => dialogs.queue[0] ?? null;

function open(d: Omit<DialogState, "resolve">): Promise<boolean> {
  return new Promise((resolve) => dialogs.queue.push({ ...d, resolve }));
}

/** Yes/No question. true if the first (Yes) button was pressed. */
export function confirm(heading: string, message: string, yes = t("Igen"), no = t("Nem"), danger = false): Promise<boolean> {
  return open({ kind: "confirm", heading, message, yes, no, danger, tone: "" });
}

const HEADINGS: Record<string, string> = { info: "Letöltés kész", warning: "Figyelem", error: "Hiba" };

/** Message with an OK button (kind: info, warning, error). */
export function message(kind: "info" | "warning" | "error", text: string): Promise<boolean> {
  return open({ kind: "message", heading: t(HEADINGS[kind]), message: text, yes: "OK", no: "", danger: false, tone: kind });
}

export function closeDialog(result: boolean) {
  const d = dialogs.queue.shift();
  d?.resolve(result);
}
