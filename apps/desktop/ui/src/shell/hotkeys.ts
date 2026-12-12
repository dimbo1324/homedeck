// Keyboard routing for the workspace, as a pure function of the event and the context.
// Digits and letters are read from `event.code`, the physical key, so `M`, `F` and the
// digit row work the same on a Russian layout and on macOS, where Alt+digit types a symbol.

export type HotkeyAction =
  | { type: "slide-step"; step: 1 | -1 }
  | { type: "slide"; index: number }
  | { type: "module"; index: number }
  | { type: "map-toggle" }
  | { type: "map-close" }
  | { type: "focus-toggle" }
  | { type: "focus-exit" };

export interface HotkeyContext {
  slideCount: number;
  moduleCount: number;
  /** How many modules from the first Alt+digit reaches. The Guide, always the last module,
   * has F1 instead, which leaves the digits for the others. Defaults to `moduleCount`. */
  digitModules?: number;
  mapOpen: boolean;
  focused: boolean;
  /** The event target is a text field or select, which keeps its own keys. */
  editable: boolean;
  /** The event target is a widget that uses the arrow keys itself (a slider, a tablist). */
  ownsArrows: boolean;
  /** A menu or a dialog is open: no workspace key may move what is underneath it. */
  blocked?: boolean;
}

export type HotkeyEvent = Pick<
  KeyboardEvent,
  "key" | "code" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey"
>;

const MAX_DIGIT = 9;

export function digitOf(code: string): number | null {
  const match = /^(?:Digit|Numpad)([1-9])$/.exec(code);
  if (!match) return null;
  const digit = Number(match[1]);
  return digit >= 1 && digit <= MAX_DIGIT ? digit : null;
}

export function resolveHotkey(event: HotkeyEvent, context: HotkeyContext): HotkeyAction | null {
  if (context.blocked) return null;
  const digit = digitOf(event.code);

  if (event.code === "F1" && !event.altKey && !event.ctrlKey && !event.metaKey) {
    return context.moduleCount > 0 ? { type: "module", index: context.moduleCount - 1 } : null;
  }
  if (event.altKey && !event.ctrlKey && !event.metaKey) {
    const reachable = context.digitModules ?? context.moduleCount;
    if (digit !== null && digit <= reachable) return { type: "module", index: digit - 1 };
    return null;
  }
  if (context.editable || event.ctrlKey || event.metaKey || event.altKey) return null;

  if (event.key === "Escape") {
    if (context.mapOpen) return { type: "map-close" };
    if (context.focused) return { type: "focus-exit" };
    return null;
  }
  if (event.code === "KeyM") return { type: "map-toggle" };
  if (context.mapOpen) return null;
  if (event.code === "KeyF") return { type: "focus-toggle" };

  if (!context.ownsArrows && event.key === "ArrowRight") return { type: "slide-step", step: 1 };
  if (!context.ownsArrows && event.key === "ArrowLeft") return { type: "slide-step", step: -1 };
  if (digit !== null && !event.shiftKey && digit <= context.slideCount) {
    return { type: "slide", index: digit - 1 };
  }
  return null;
}

const ARROW_OWNERS =
  "[role='slider'],[role='tablist'],[role='radiogroup'],[role='listbox'],[role='grid'],[role='tree'],[role='menu']";

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target.tagName === "TEXTAREA" || target.tagName === "SELECT") return true;
  if (target.tagName !== "INPUT") return false;
  const type = (target as HTMLInputElement).type;
  return !["checkbox", "radio", "button", "submit", "range"].includes(type);
}

export function overlayIsOpen(root: ParentNode = document): boolean {
  return root.querySelector("[data-overlay]") !== null;
}

export function ownsArrowKeys(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target instanceof HTMLInputElement && target.type === "range") return true;
  return target.closest(ARROW_OWNERS) !== null;
}
