import { describe, expect, it } from "vitest";

import { en } from "@/i18n/en";

import { MODULES } from "./registry";
import { assertUniqueIds, ordinal, resolveActive, slideIdAt, slideIndexOf } from "./resolve";

describe("module registry", () => {
  it("has the modules in switcher order, each with its slides, and the Guide last", () => {
    expect(MODULES.map((module) => module.id)).toEqual([
      "pack",
      "system",
      "disk",
      "environment",
      "autostart",
      "inventory",
      "transcribe",
      "telegram",
      "assistant",
      "guide",
    ]);
    expect(MODULES.at(-1)?.id).toBe("guide");
    expect(MODULES[0]?.slides.map((slide) => slide.id)).toEqual([
      "project",
      "settings",
      "security",
      "preview",
      "export",
      "result",
      "analytics",
      "history",
      "sterile",
    ]);
    expect(MODULES.slice(1).map((module) => module.slides.map((slide) => slide.id))).toEqual([
      ["overview", "processes", "ports"],
      ["volumes", "scan", "largest", "reclaim"],
      ["tools", "variables", "path"],
      ["entries"],
      ["start", "questions", "progress", "result"],
      ["files", "console", "result", "components"],
      ["overview", "library", "search", "data", "settings"],
      ["chat", "knowledge", "models"],
      ["guide"],
    ]);
  });

  it("fits every module but the Guide on Alt+1–9, the Guide on F1, and every slide on 1–9", () => {
    expect(MODULES.slice(0, -1).length).toBeLessThanOrEqual(9);
    expect(MODULES.at(-1)?.id).toBe("guide");
    for (const module of MODULES) expect(module.slides.length).toBeLessThanOrEqual(9);
  });

  it("shifts the palette a little, not a lot, between modules", () => {
    const hues = MODULES.map((module) => module.hue);
    expect(new Set(hues).size).toBe(hues.length);
    const spread = Math.max(...hues) - Math.min(...hues);
    expect(spread).toBeGreaterThan(0);
    expect(spread).toBeLessThanOrEqual(30);
  });

  it("references only translation keys that exist", () => {
    for (const module of MODULES) {
      expect(en[module.titleKey]).toBeTruthy();
      for (const slide of module.slides) {
        expect(en[slide.titleKey]).toBeTruthy();
      }
    }
  });

  it("rejects duplicate ids", () => {
    expect(() =>
      assertUniqueIds([
        { id: "a", slides: [] },
        { id: "a", slides: [] },
      ]),
    ).toThrow(/Duplicate module/);
    expect(() => assertUniqueIds([{ id: "a", slides: [{ id: "x" }, { id: "x" }] }])).toThrow(
      /Duplicate slide/,
    );
  });
});

describe("resolving the active location", () => {
  const modules = [
    { id: "pack", slides: [{ id: "project" }, { id: "export" }] },
    { id: "system", slides: [{ id: "overview" }, { id: "ports" }] },
  ];

  it("remembers a slide per module", () => {
    const location = resolveActive(modules, "system", { pack: "export", system: "ports" });
    expect(location.moduleIndex).toBe(1);
    expect(location.slideIndex).toBe(1);
    expect(resolveActive(modules, "pack", { pack: "export" }).slideIndex).toBe(1);
  });

  it("falls back to the first module and first slide for unknown ids", () => {
    const location = resolveActive(modules, "gone", { gone: "x" });
    expect(location.module.id).toBe("pack");
    expect(location.slideIndex).toBe(0);
    expect(slideIndexOf(modules[0]!, "removed")).toBe(0);
  });

  it("maps indices back to ids and formats ordinals", () => {
    expect(slideIdAt(modules[1]!, 1)).toBe("ports");
    expect(slideIdAt(modules[1]!, 7)).toBe("overview");
    expect(ordinal(0)).toBe("01");
    expect(ordinal(11)).toBe("12");
  });
});
