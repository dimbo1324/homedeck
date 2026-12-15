import { describe, expect, it } from "vitest";

import { CONSENT_VERSION, needsConsent } from "./consent";
import { filterFindings, groupByFile } from "./findings";
import { parseStep, stepState } from "./pipeline";
import { BRAND_LOGO, nextTheme, resolveTheme } from "./theme";
import { scrollToIndex, visibleRange } from "./virtual";
import { formatWatchSummary } from "./watchSummary";
import { clampZoom, stepZoom, zoomShortcut, ZOOM_MAX, ZOOM_MIN } from "./zoomMath";
import { FINDINGS } from "@/api/mock/fixtures";

describe("consent gate", () => {
  it("is shown when nothing was accepted", () => {
    expect(needsConsent(undefined)).toBe(true);
    expect(needsConsent(null)).toBe(true);
    expect(needsConsent(0)).toBe(true);
  });

  it("is hidden for the current version and anything newer", () => {
    expect(needsConsent(CONSENT_VERSION)).toBe(false);
    expect(needsConsent(CONSENT_VERSION + 1)).toBe(false);
  });

  it("is shown again for an older accepted version", () => {
    expect(needsConsent(2)).toBe(true);
    expect(needsConsent(3)).toBe(true);
    expect(needsConsent(4)).toBe(true);
    expect(needsConsent(5)).toBe(false);
    expect(needsConsent(CONSENT_VERSION - 1)).toBe(true);
    expect(needsConsent(Number.NaN)).toBe(true);
  });
});

describe("theme", () => {
  it("resolves system against the OS preference", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
  });

  it("uses the dark logo everywhere", () => {
    expect(BRAND_LOGO).toBe("/brand/logo-dark.png");
  });

  it("cycles light → dark → system → light", () => {
    expect(nextTheme("light")).toBe("dark");
    expect(nextTheme("dark")).toBe("system");
    expect(nextTheme("system")).toBe("light");
  });
});

describe("pipeline steps", () => {
  it("parses the engine's ordinal labels", () => {
    expect(parseStep("3/8: git")).toEqual({ ordinal: 3, total: 8 });
    expect(parseStep(" 10 / 12 x")).toEqual({ ordinal: 10, total: 12 });
    expect(parseStep("git")).toBeNull();
    expect(parseStep("0/8")).toBeNull();
    expect(parseStep(null)).toBeNull();
  });

  it("classifies a step from the counters alone", () => {
    expect(stepState(2, 3, null)).toBe("done");
    expect(stepState(4, 3, 4)).toBe("running");
    expect(stepState(5, 3, 4)).toBe("pending");
  });
});

describe("virtual range", () => {
  it("covers the viewport plus overscan and never runs past the list", () => {
    expect(visibleRange(0, 300, 30, 1000, 5)).toEqual({
      start: 0,
      end: 16,
      offsetTop: 0,
      totalHeight: 30_000,
    });
    const middle = visibleRange(3000, 300, 30, 1000, 5);
    expect(middle.start).toBe(95);
    expect(middle.end).toBe(116);
    expect(middle.offsetTop).toBe(95 * 30);
    expect(visibleRange(29_900, 300, 30, 1000, 5).end).toBe(1000);
  });

  it("handles an empty list", () => {
    expect(visibleRange(0, 300, 30, 0, 5)).toEqual({
      start: 0,
      end: 0,
      offsetTop: 0,
      totalHeight: 0,
    });
  });

  it("scrolls just enough to reveal a row", () => {
    expect(scrollToIndex(2, 0, 300, 30)).toBe(0);
    expect(scrollToIndex(20, 0, 300, 30)).toBe(330);
    expect(scrollToIndex(1, 300, 300, 30)).toBe(30);
  });
});

describe("watch summary", () => {
  it("names the project and lists paths", () => {
    expect(formatWatchSummary(["a.ts", "b.ts"], "/p")).toBe(
      "2 file(s) changed in /p\n- a.ts\n- b.ts",
    );
  });

  it("caps the list and marks a truncated count as a floor", () => {
    const paths = Array.from({ length: 25 }, (_, index) => `f${index}`);
    const text = formatWatchSummary(paths, null, true);
    expect(text.startsWith("25+ file(s) changed\n")).toBe(true);
    expect(text.endsWith("- … and 5 more")).toBe(true);
  });
});

describe("zoom arithmetic", () => {
  it("steps along the grid even from a derived factor", () => {
    expect(stepZoom(0.87, 1)).toBe(0.9);
    expect(stepZoom(0.87, -1)).toBe(0.85);
    expect(stepZoom(1.2, 1)).toBe(1.25);
    expect(stepZoom(ZOOM_MIN, 1)).toBe(0.75);
  });

  it("clamps to the configured range", () => {
    expect(stepZoom(ZOOM_MAX, 1)).toBe(ZOOM_MAX);
    expect(clampZoom(3)).toBe(ZOOM_MAX);
    expect(clampZoom(Number.NaN)).toBe(1);
  });

  it("maps Ctrl shortcuts and ignores Ctrl+Alt", () => {
    const key = (k: string, extra = {}) => ({
      ctrlKey: true,
      metaKey: false,
      altKey: false,
      key: k,
      ...extra,
    });
    expect(zoomShortcut(key("="))).toBe("in");
    expect(zoomShortcut(key("-"))).toBe("out");
    expect(zoomShortcut(key("0"))).toBe("reset");
    expect(zoomShortcut(key("0", { altKey: true }))).toBeNull();
    expect(zoomShortcut({ ...key("+"), ctrlKey: false })).toBeNull();
  });
});

describe("findings", () => {
  it("filters by severity and text", () => {
    expect(filterFindings(FINDINGS, "critical", "")).toHaveLength(2);
    expect(filterFindings(FINDINGS, "warning", "")).toHaveLength(2);
    expect(filterFindings(FINDINGS, "all", "TLS")).toHaveLength(1);
  });

  it("groups by file in first-seen order", () => {
    const groups = groupByFile([...FINDINGS, { ...FINDINGS[0]!, rule: "again" }]);
    expect(groups.map(([file]) => file)).toEqual([
      ".env",
      "src\\api\\keys.ts",
      "server\\certs\\dev.pem",
      "server\\main.go",
    ]);
    expect(groups[0]?.[1]).toHaveLength(2);
  });
});
