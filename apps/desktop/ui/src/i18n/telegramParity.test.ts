import { describe, expect, it } from "vitest";

import { GUIDE } from "./guide";
import { commandErrorsEn } from "./en/commandErrors";
import { helpTelegramEn } from "./en/helpTelegram";
import { telegramEn } from "./en/telegram";
import { commandErrorsRu } from "./ru/commandErrors";
import { helpTelegramRu } from "./ru/helpTelegram";
import { telegramRu } from "./ru/telegram";

import errorRs from "../../../src-tauri/src/error.rs?raw";

const keysOf = (dictionary: Record<string, string>) => Object.keys(dictionary).sort();
const placeholders = (text: string) =>
  [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

const PAIRS: Array<[string, Record<string, string>, Record<string, string>]> = [
  ["telegram.ts", telegramEn, telegramRu],
  ["helpTelegram.ts", helpTelegramEn, helpTelegramRu],
];

describe("the Telegram texts exist in both languages", () => {
  it.each(PAIRS)("%s has the same keys in English and Russian", (_name, en, ru) => {
    const english = keysOf(en);
    const russian = keysOf(ru);
    expect(english.filter((key) => !russian.includes(key))).toEqual([]);
    expect(russian.filter((key) => !english.includes(key))).toEqual([]);
  });

  it.each(PAIRS)("%s uses the same placeholders and has no empty text", (_name, en, ru) => {
    for (const key of Object.keys(en)) {
      expect({ key, names: placeholders(ru[key] ?? "") }).toEqual({
        key,
        names: placeholders(en[key] ?? ""),
      });
      expect(en[key]?.trim()).toBeTruthy();
      expect(ru[key]?.trim()).toBeTruthy();
    }
  });

  it("has a help topic pair for each of the module's slides", () => {
    for (const slide of ["overview", "library", "search", "data", "settings"]) {
      for (const part of ["short", "body"]) {
        const key = `help.slide.telegram.${slide}.${part}`;
        expect(key in helpTelegramEn, key).toBe(true);
        expect(key in helpTelegramRu, key).toBe(true);
      }
    }
  });

  it("has the module's Guide chapters in both languages", () => {
    for (const anchor of ["telegram", "telegram-search"] as const) {
      expect(GUIDE.en[anchor].body.length).toBeGreaterThan(200);
      expect(GUIDE.ru[anchor].body.length).toBeGreaterThan(200);
    }
  });

  it("has a sentence for each of the module's error codes in both languages", () => {
    const source = errorRs.split(String.fromCharCode(13)).join("");
    const block = source.slice(
      source.indexOf('// Module "Telegram"'),
      source.indexOf("pub const ALL"),
    );
    const codes = [...block.matchAll(/pub const [A-Z_]+: &str = "([a-z_]+)";/g)].map(
      (match) => match[1] as string,
    );
    expect(codes).toContain("archive_locked");
    expect(codes).toContain("query_invalid");
    expect(codes).toContain("collector_running");
    expect(codes).toContain("pack_refused");
    expect(codes.length).toBe(19);
    const en = commandErrorsEn as Record<string, string>;
    const ru = commandErrorsRu as Record<string, string>;
    for (const code of codes) {
      expect(en[`error.${code}`], `en ${code}`).toBeTruthy();
      expect(ru[`error.${code}`], `ru ${code}`).toBeTruthy();
    }
  });
});
