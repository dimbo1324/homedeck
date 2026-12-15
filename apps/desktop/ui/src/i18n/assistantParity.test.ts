import { describe, expect, it } from "vitest";

import { GUIDE } from "./guide";
import { assistantEn } from "./en/assistant";
import { commandErrorsEn } from "./en/commandErrors";
import { assistantRu } from "./ru/assistant";
import { commandErrorsRu } from "./ru/commandErrors";

import errorRs from "../../../src-tauri/src/error.rs?raw";

const keysOf = (dictionary: Record<string, string>) => Object.keys(dictionary).sort();
const placeholders = (text: string) =>
  [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

describe("the Assistant's texts exist in both languages", () => {
  it("have the same keys in English and Russian", () => {
    const english = keysOf(assistantEn);
    const russian = keysOf(assistantRu);
    expect(english.filter((key) => !russian.includes(key))).toEqual([]);
    expect(russian.filter((key) => !english.includes(key))).toEqual([]);
  });

  it("use the same placeholders and have no empty text", () => {
    const ru = assistantRu as Record<string, string>;
    const en = assistantEn as Record<string, string>;
    for (const key of Object.keys(en)) {
      expect({ key, names: placeholders(ru[key] ?? "") }).toEqual({
        key,
        names: placeholders(en[key] ?? ""),
      });
      expect(en[key]?.trim()).toBeTruthy();
      expect(ru[key]?.trim()).toBeTruthy();
    }
  });

  it("have a Guide chapter in both languages", () => {
    expect(GUIDE.en.assistant.body.length).toBeGreaterThan(400);
    expect(GUIDE.ru.assistant.body.length).toBeGreaterThan(400);
  });

  it("have a sentence for each of the module's error codes in both languages", () => {
    const source = errorRs.split(String.fromCharCode(13)).join("");
    const block = source.slice(
      source.indexOf('// Module "Assistant"'),
      source.indexOf('// Module "Telegram" (Q69): the archive'),
    );
    const codes = [...block.matchAll(/pub const [A-Z_]+: &str = "([a-z_]+)";/g)].map(
      (match) => match[1] as string,
    );
    expect(codes).toContain("assistant_busy");
    expect(codes.length).toBe(11);
    const en = commandErrorsEn as Record<string, string>;
    const ru = commandErrorsRu as Record<string, string>;
    for (const code of codes) {
      expect(en[`error.${code}`], `en ${code}`).toBeTruthy();
      expect(ru[`error.${code}`], `ru ${code}`).toBeTruthy();
    }
  });
});
