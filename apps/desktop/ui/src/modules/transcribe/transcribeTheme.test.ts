import { describe, expect, it } from "vitest";

import raw from "@/styles/transcribe.css?raw";

const css = raw.replace(/\r\n/g, "\n");

function block(selector: string): Map<string, string> {
  const start = css.indexOf(`${selector} {`);
  expect(start, selector).toBeGreaterThanOrEqual(0);
  const body = css.slice(css.indexOf("{", start) + 1, css.indexOf("}", start));
  const entries = [...body.matchAll(/(--[\w-]+|color-scheme)\s*:\s*([^;]+);/g)].map(
    (match) => [match[1]!, match[2]!.trim()] as const,
  );
  return new Map(entries);
}

const DARK = ':root[data-module="transcribe"],\n:root[data-module="transcribe"][data-theme]';
const LIGHT = ':root[data-module="transcribe"][data-theme="light"]';

describe("the module's two looks", () => {
  it("are dark by default and light under the light theme", () => {
    expect(block(DARK).get("color-scheme")).toBe("dark");
    expect(block(LIGHT).get("color-scheme")).toBe("light");
  });

  it("let no colour of the dark look through into the light one", () => {
    const dark = block(DARK);
    const light = block(LIGHT);
    const missing = [...dark.keys()].filter((name) => !light.has(name));
    expect(missing).toEqual([]);
    for (const name of ["--bg-app", "--surface-1", "--fg", "--accent", "--on-accent"]) {
      expect(light.get(name), name).not.toBe(dark.get(name));
    }
  });

  it("keeps text and accents dark on the light ground", () => {
    const light = block(LIGHT);
    expect(light.get("--bg-app")).toBe("#eef6f2");
    expect(light.get("--surface-1")).toBe("#ffffff");
    for (const name of ["--fg", "--fg-2", "--fg-3", "--accent", "--tx-link"]) {
      const hex = light.get(name)!;
      const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
      expect(0.2126 * r! + 0.7152 * g! + 0.0722 * b!, name).toBeLessThan(120);
    }
  });
});
