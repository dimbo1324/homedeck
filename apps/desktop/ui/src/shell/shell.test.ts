import { describe, expect, it } from "vitest";

import {
  advance,
  initialPosition,
  normalizeIndex,
  settle,
  shortestDelta,
  trackFraction,
} from "./carousel";
import { digitOf, type HotkeyContext, type HotkeyEvent, resolveHotkey } from "./hotkeys";

describe("carousel", () => {
  it("wraps indices in both directions", () => {
    expect(normalizeIndex(-1, 5)).toBe(4);
    expect(normalizeIndex(5, 5)).toBe(0);
    expect(normalizeIndex(3, 0)).toBe(0);
  });

  it("finds the shortest way round", () => {
    expect(shortestDelta(4, 0, 5)).toBe(-1);
    expect(shortestDelta(1, 4, 5)).toBe(2);
  });

  it("slides in from the right when stepping forward across the wrap", () => {
    const end = advance(initialPosition(4), 0, 5, 1);
    expect(end).toEqual({ active: 0, previous: 4, direction: 1 });
  });

  it("takes the shortest direction for a direct jump", () => {
    expect(advance(initialPosition(0), 4, 5).direction).toBe(-1);
    expect(advance(initialPosition(0), 2, 5).direction).toBe(1);
  });

  it("is a no-op for the current slide and settles the leaving one", () => {
    const start = initialPosition(2);
    expect(advance(start, 2, 5)).toBe(start);
    const moved = advance(start, 3, 5);
    expect(settle(moved, 2).previous).toBeNull();
    expect(settle(moved, 1)).toBe(moved);
  });

  it("places the dock marker along the track", () => {
    expect(trackFraction(0, 9)).toBe(0);
    expect(trackFraction(8, 9)).toBe(1);
    expect(trackFraction(0, 1)).toBe(0);
  });
});

const context: HotkeyContext = {
  slideCount: 9,
  moduleCount: 2,
  mapOpen: false,
  focused: false,
  editable: false,
  ownsArrows: false,
};

const key = (code: string, extra: Partial<HotkeyEvent> = {}): HotkeyEvent => ({
  key: code.replace(/^(Digit|Key)/, "").toLowerCase(),
  code,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  ...extra,
});

describe("hotkeys", () => {
  it("reads digits from the physical key", () => {
    expect(digitOf("Digit3")).toBe(3);
    expect(digitOf("Numpad9")).toBe(9);
    expect(digitOf("Digit0")).toBeNull();
    expect(digitOf("KeyA")).toBeNull();
  });

  it("switches modules with Alt+digit, even from a text field, within range", () => {
    expect(resolveHotkey(key("Digit2", { altKey: true }), context)).toEqual({
      type: "module",
      index: 1,
    });
    expect(resolveHotkey(key("Digit2", { altKey: true }), { ...context, editable: true })).toEqual({
      type: "module",
      index: 1,
    });
    expect(resolveHotkey(key("Digit3", { altKey: true }), context)).toBeNull();
  });

  it("opens the Guide, the last module, with F1, and leaves the digits to the others", () => {
    const crowded: HotkeyContext = { ...context, moduleCount: 9, digitModules: 8 };
    expect(resolveHotkey(key("F1"), crowded)).toEqual({ type: "module", index: 8 });
    expect(resolveHotkey(key("F1"), { ...crowded, editable: true })).toEqual({
      type: "module",
      index: 8,
    });
    expect(resolveHotkey(key("Digit8", { altKey: true }), crowded)).toEqual({
      type: "module",
      index: 7,
    });
    expect(resolveHotkey(key("Digit9", { altKey: true }), crowded)).toBeNull();
    expect(resolveHotkey(key("F1", { altKey: true }), crowded)).toBeNull();
    expect(resolveHotkey(key("F1", { ctrlKey: true }), crowded)).toBeNull();
    expect(resolveHotkey(key("F1"), { ...crowded, blocked: true })).toBeNull();
  });

  it("jumps to slides with digits and steps with arrows", () => {
    expect(resolveHotkey(key("Digit4"), context)).toEqual({ type: "slide", index: 3 });
    expect(resolveHotkey({ ...key("ArrowRight"), key: "ArrowRight" }, context)).toEqual({
      type: "slide-step",
      step: 1,
    });
    expect(resolveHotkey({ ...key("ArrowLeft"), key: "ArrowLeft" }, context)).toEqual({
      type: "slide-step",
      step: -1,
    });
    expect(resolveHotkey(key("Digit4"), { ...context, slideCount: 3 })).toBeNull();
  });

  it("leaves arrows to widgets that use them and keys to text fields", () => {
    expect(
      resolveHotkey({ ...key("ArrowRight"), key: "ArrowRight" }, { ...context, ownsArrows: true }),
    ).toBeNull();
    expect(resolveHotkey(key("KeyM"), { ...context, editable: true })).toBeNull();
    expect(resolveHotkey(key("Digit1", { ctrlKey: true }), context)).toBeNull();
  });

  it("toggles the map and focus mode, and Escape closes them in that order", () => {
    expect(resolveHotkey(key("KeyM", { key: "ь" }), context)).toEqual({ type: "map-toggle" });
    expect(resolveHotkey(key("KeyF"), context)).toEqual({ type: "focus-toggle" });
    expect(
      resolveHotkey(
        { ...key("Escape"), key: "Escape" },
        { ...context, mapOpen: true, focused: true },
      ),
    ).toEqual({ type: "map-close" });
    expect(
      resolveHotkey({ ...key("Escape"), key: "Escape" }, { ...context, focused: true }),
    ).toEqual({ type: "focus-exit" });
    expect(resolveHotkey({ ...key("Escape"), key: "Escape" }, context)).toBeNull();
  });

  it("swallows slide keys while the map is open", () => {
    expect(resolveHotkey(key("Digit2"), { ...context, mapOpen: true })).toBeNull();
    expect(resolveHotkey(key("KeyF"), { ...context, mapOpen: true })).toBeNull();
  });
});
