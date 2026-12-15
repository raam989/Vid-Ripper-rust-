// Dialogs in one place. The caller can wait for the answer: `if (await confirm(...))`. One dialog
// shows at a time; a new question that comes meanwhile waits in a queue and appears after the
// previous one closes (so no answer is lost).
import { t } from "./i18n";

export interface DialogState {
  kind: "message" | "confirm" | "choice";
  heading: string;
  message: string;
  yes: string;
  no: string;
  danger: boolean;
  /** "error": red title */
  tone: string;
  /** "choice": the button labels, left to right (the last one is the main button) */
  choices?: string[];
  /** confirm/message: true/false; choice: the index of the button (-1: closed) */
  resolve: (v: boolean | number) => void;
}

export const dialogs = $state({ queue: [] as DialogState[] });

/** The dialog showing now (the head of the queue). */
export const currentDialog = () => dialogs.queue[0] ?? null;

function open(d: Omit<DialogState, "resolve">): Promise<boolean> {
  return new Promise((resolve) => dialogs.queue.push({ ...d, resolve: (v) => resolve(v === true) }));
}

/** A choice between several buttons. Returns the index of the button in `buttons` (-1 if the dialog
 *  was closed). The buttons show in reverse order: the first one goes to the right (main button). */
export function choose(heading: string, message: string, buttons: string[]): Promise<number> {
  return new Promise((resolve) => dialogs.queue.push({
    kind: "choice", heading, message, yes: "", no: "", danger: false, tone: "", choices: buttons,
    resolve: (v) => resolve(typeof v === "number" ? v : -1),
  }));
}

/** One button of the choice dialog. */
export function closeChoice(index: number) {
  const d = dialogs.queue.shift();
  d?.resolve(index);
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

/** An information message with its own title and one OK button. */
export function notice(heading: string, text: string): Promise<boolean> {
  return open({ kind: "message", heading, message: text, yes: "OK", no: "", danger: false, tone: "info" });
}

export function closeDialog(result: boolean) {
  const d = dialogs.queue.shift();
  d?.resolve(result);
}
