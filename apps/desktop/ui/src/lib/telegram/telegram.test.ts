import { describe, expect, it } from "vitest";
import { isCollecting } from "./collector";
import { dialogKind, TELEGRAM_MEDIA_TYPES, TELEGRAM_TRIM_SHARES } from "./upkeep";

import { DICTIONARIES, type Translate, translate } from "@/i18n/translate";

import { floorText } from "./floor";
import { formatMoment, formatOptionalMoment } from "./format";
import { highlightPieces, highlightRanges, queryErrorPosition, searchTerms } from "./highlight";
import { PERIOD_CHOICES, periodText } from "./period";

describe("the words of a query to emphasise", () => {
  it("takes words and quoted phrases, and leaves out exclusions, filters and operators", () => {
    expect(searchTerms('bank "open an account" -wine OR has:link chat:uy (cash)')).toEqual([
      "bank",
      "open an account",
      "cash",
    ]);
    expect(searchTerms('-"not this" | x')).toEqual(["x"]);
    expect(searchTerms("   ")).toEqual([]);
  });

  it("marks matches regardless of case and accents, and maps them to the shown text", () => {
    const text = "Itaú pays; ITAU asked; itau.";
    const marked = highlightRanges(text, ["itau"]);
    expect(marked.map((range) => text.slice(range.start, range.end))).toEqual([
      "Itaú",
      "ITAU",
      "itau",
    ]);
  });

  it("merges overlapping matches and never changes the text", () => {
    const text = "bank account bank";
    const pieces = highlightPieces(text, ["bank ac", "account", "bank"]);
    expect(pieces.map((piece) => piece.text).join("")).toBe(text);
    expect(pieces.filter((piece) => piece.marked).map((piece) => piece.text)).toEqual([
      "bank account",
      "bank",
    ]);
  });

  it("handles letters outside the basic plane and text with no match", () => {
    const text = "a \u{1F600} bank";
    const pieces = highlightPieces(text, ["bank"]);
    expect(pieces.map((piece) => piece.text).join("")).toBe(text);
    expect(pieces.at(-1)).toEqual({ text: "bank", marked: true });
    expect(highlightPieces("nothing here", ["zzz"])).toEqual([
      { text: "nothing here", marked: false },
    ]);
    expect(highlightPieces("", ["x"])).toEqual([]);
  });

  it("marks Cyrillic text too", () => {
    const text = "\u041a\u043d\u0438\u0433\u0430 \u043c\u0435\u0441\u044f\u0446\u0430";
    const marked = highlightPieces(text, ["\u043a\u043d\u0438\u0433"]);
    expect(marked[0]).toEqual({ text: "\u041a\u043d\u0438\u0433", marked: true });
  });

  it("reads the position the backend names, and only when it is there", () => {
    expect(queryErrorPosition("the closing quote is missing (character 14)")).toBe(14);
    expect(queryErrorPosition("the query is empty")).toBeNull();
    expect(queryErrorPosition("(character 3) and then more")).toBeNull();
  });
});

describe("moments", () => {
  it("shows seconds and a zone name, never a bare date", () => {
    const text = formatMoment(1_796_100_000, "en");
    expect(text).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \S+$/);
    expect(formatMoment(1_796_100_000, "ru")).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \S+$/);
    expect(formatOptionalMoment(null, "en")).toBe("\u2013");
    expect(formatMoment(Number.NaN, "en")).toBe("\u2013");
  });
});

describe("periods", () => {
  it("sends the text the backend's parser reads, or nothing", () => {
    expect(periodText("any", "ignored")).toBeNull();
    expect(periodText("7d", "")).toBe("7d");
    expect(periodText("last week", "")).toBe("last week");
    expect(periodText("custom", "  2026-11 ")).toBe("2026-11");
    expect(periodText("custom", "   ")).toBeNull();
    expect(PERIOD_CHOICES.map((choice) => choice.id)).toContain("custom");
  });
});

describe("why older messages are missing", () => {
  const en: Translate = (key, params) => translate("en", key, params);
  const ru: Translate = (key, params) => translate("ru", key, params);

  it("names each reason the archive records, and any other as it is written", () => {
    expect(floorText(en, "manual_trim_50")).toBe("trimmed by hand (50%)");
    expect(floorText(en, "disk")).toBe("stopped because the disk was full");
    expect(floorText(en, "manual_delete")).toBe("files were deleted by hand");
    expect(floorText(en, "packed")).toBe("packed");
    expect(floorText(ru, "manual_trim_25")).toContain("25%");
  });

  it("has every floor sentence in both languages", () => {
    for (const key of Object.keys(DICTIONARIES.en).filter((name) =>
      name.startsWith("telegram.floor."),
    )) {
      expect(DICTIONARIES.ru[key as keyof typeof DICTIONARIES.ru]).toBeTruthy();
    }
  });
});

describe("the collector's state and the upkeep's choices", () => {
  it("counts only a running or paused collector as collecting", () => {
    expect(isCollecting("running")).toBe(true);
    expect(isCollecting("paused")).toBe(true);
    for (const state of ["stopped", "need_login", "starting", "error"] as const) {
      expect(isCollecting(state)).toBe(false);
    }
    expect(isCollecting(null)).toBe(false);
  });

  it("names a dialog kind it does not know as other", () => {
    expect(dialogKind("channel")).toBe("channel");
    expect(dialogKind("forum_of_the_future")).toBe("other");
  });

  it("offers exactly the shares and media kinds the engine accepts", () => {
    expect(TELEGRAM_TRIM_SHARES).toEqual([25, 50, 75]);
    expect(TELEGRAM_MEDIA_TYPES).toHaveLength(7);
  });
});
