import { describe, expect, it } from "vitest";

import { commandErrorsEn } from "./en/commandErrors";
import { helpTranscribeEn } from "./en/helpTranscribe";
import { transcribeEn } from "./en/transcribe";
import { commandErrorsRu } from "./ru/commandErrors";
import { helpTranscribeRu } from "./ru/helpTranscribe";
import { transcribeRu } from "./ru/transcribe";

import transcribeErrorRs from "../../../../../crates/homedeck-transcribe/src/error.rs?raw";
import updatesErrorRs from "../../../../../crates/homedeck-transcribe-updates/src/error.rs?raw";

const keysOf = (dictionary: Record<string, string>) => Object.keys(dictionary).sort();
const placeholders = (text: string) =>
  [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

function rustConstants(source: string, module: string): string[] {
  const body = new RegExp(`pub mod ${module} \\{([\\s\\S]*?)\\n\\}`).exec(source)?.[1] ?? "";
  return [...body.matchAll(/pub const \w+: &str = "([^"]+)";/g)].map((match) => match[1] as string);
}

const PAIRS: Array<[string, Record<string, string>, Record<string, string>]> = [
  ["transcribe.ts", transcribeEn, transcribeRu],
  ["helpTranscribe.ts", helpTranscribeEn, helpTranscribeRu],
];

describe("the Transcription texts exist in both languages", () => {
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
    for (const slide of ["files", "console", "result", "components"]) {
      for (const part of ["short", "body"]) {
        const key = `help.slide.transcribe.${slide}.${part}`;
        expect(key in helpTranscribeEn, key).toBe(true);
        expect(key in helpTranscribeRu, key).toBe(true);
      }
    }
  });

  it("has the module's error codes in both languages", () => {
    const en = commandErrorsEn as Record<string, string>;
    const ru = commandErrorsRu as Record<string, string>;
    expect(Object.keys(en).filter((key) => !(key in ru))).toEqual([]);
    expect(Object.keys(ru).filter((key) => !(key in en))).toEqual([]);
  });
});

describe("every backend code has a sentence in both languages", () => {
  const commandCodes = [
    ...rustConstants(transcribeErrorRs, "code"),
    ...rustConstants(updatesErrorRs, "code"),
  ];
  const warningCodes = rustConstants(transcribeErrorRs, "warning");
  const jobCodes = [
    "not_media",
    "no_audio",
    "too_long",
    "engine_failed",
    "bad_engine_output",
    "write_failed",
  ];

  it("reads the codes out of the Rust crates", () => {
    expect(commandCodes).toContain("engine_missing");
    expect(commandCodes).toContain("checksum_mismatch");
    expect(warningCodes).toContain("pdf_no_browser");
    expect(warningCodes.length).toBe(7);
  });

  it("covers each command and update error code as error.<code>, apart from the per-file ones", () => {
    const missing: string[] = [];
    for (const code of new Set(commandCodes)) {
      if (jobCodes.includes(code)) continue;
      const key = `error.${code}`;
      if (!(key in commandErrorsEn) || !(key in commandErrorsRu)) missing.push(key);
    }
    expect(missing).toEqual([]);
  });

  it("covers each warning code as transcribe.warning.<code>", () => {
    for (const code of warningCodes) {
      const key = `transcribe.warning.${code}`;
      expect(key in transcribeEn, key).toBe(true);
      expect(key in transcribeRu, key).toBe(true);
    }
  });

  it("covers each per-file failure code as transcribe.jobError.<code>, and those exist as codes", () => {
    for (const code of jobCodes) {
      expect(commandCodes, code).toContain(code);
      const key = `transcribe.jobError.${code}`;
      expect(key in transcribeEn, key).toBe(true);
      expect(key in transcribeRu, key).toBe(true);
    }
  });

  it("names every stage, update phase and item state", () => {
    const stages = [
      "queued",
      "extracting_audio",
      "loading_model",
      "detecting_speech",
      "recognising",
      "separating_speakers",
      "retrying_on_cpu",
      "writing_documents",
      "printing_pdf",
      "done",
      "failed",
      "skipped",
      "cancelled",
    ];
    const groups: Record<string, string[]> = {
      "transcribe.stage": stages,
      "transcribe.phase": [
        "downloading",
        "verifying",
        "extracting",
        "smoke_test",
        "installing",
        "done",
        "failed",
        "cancelled",
      ],
      "transcribe.itemState": ["up_to_date", "update_available", "not_installed", "unknown"],
      "transcribe.layer": ["built_in", "remote", "local"],
      "transcribe.process": ["ffmpeg", "engine", "browser"],
      "transcribe.toolsSource": ["setting", "homedeck_env", "legacy_env", "default"],
    };
    for (const [prefix, codes] of Object.entries(groups)) {
      for (const code of codes) {
        const key = `${prefix}.${code}`;
        expect(key in transcribeEn, key).toBe(true);
        expect(key in transcribeRu, key).toBe(true);
      }
    }
  });
});
