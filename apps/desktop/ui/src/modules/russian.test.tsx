import { screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import { GUIDE_SECTIONS } from "@/i18n/guide/anchors";
import { GUIDE } from "@/i18n/guide";
import { DICTIONARIES, type TranslationKey } from "@/i18n/translate";
import { renderApp, resetStores } from "@/test/harness";

import { MODULES } from "./registry";

beforeEach(() => resetStores());

/** English interface words that must never reach a Russian screen. Data that the user's
 * own computer supplies (a process name, a tool, a path) is not on this list. */
const ENGLISH_UI_WORDS = [
  "Refresh",
  "Refreshing",
  "Search",
  "Read-only",
  "Processes",
  "Ports",
  "Settings",
  "Export",
  "Cancel",
  "Close",
  "Open",
  "Scan",
  "Choose",
  "Largest",
  "Volumes",
  "Folder",
  "Nothing",
  "Enabled",
  "Disabled",
  "Machine",
  "Masked",
  "Missing",
  "Duplicate",
  "Show",
  "Save",
  "Help",
  "Guide",
  "Quick",
  "Minimal",
  "Security",
  "Overview",
  "Entries",
  "Measuring",
  "Listening",
  "Nothing matches",
  "administrator",
  "overview, entry points",
];

/** What appears on a slide only after the mock backend has delivered its data. A slide
 * missing here shows no backend data on first render. */
const LOADED_MARKER: Record<string, string> = {
  "system/overview": "total-cpu",
  "system/processes": "process-row",
  "system/ports": "port-row",
  "disk/volumes": "volume",
  "environment/tools": "tool-row",
  "environment/variables": "variable-row",
  "environment/path": "path-row",
  "autostart/entries": "autostart-row",
  "transcribe/components": "transcribe-engine",
  "telegram/overview": "telegram-overview",
  "telegram/data": "telegram-data",
  "telegram/settings": "telegram-settings",
};

const WORD = (word: string) => new RegExp(`(^|[^\\p{L}])${word}([^\\p{L}]|$)`, "u");

/** Everything a person can read on screen or hear from a screen reader. */
function visibleStrings(root: HTMLElement): string {
  const parts: string[] = [root.textContent ?? ""];
  for (const element of root.querySelectorAll<HTMLElement>("[aria-label],[title],[placeholder]")) {
    for (const name of ["aria-label", "title", "placeholder"]) {
      const value = element.getAttribute(name);
      if (value) parts.push(value);
    }
  }
  return parts.join("\n");
}

describe("the Russian interface", () => {
  for (const module of MODULES) {
    for (const slide of module.slides) {
      it(`shows no English interface words on ${module.id} / ${slide.id}`, async () => {
        await renderApp(
          {},
          {
            language: "ru",
            activeModule: module.id,
            slideByModule: { [module.id]: slide.id },
          },
        );
        const marker = LOADED_MARKER[`${module.id}/${slide.id}`];
        if (marker) await screen.findAllByTestId(marker);
        const section = document.querySelector<HTMLElement>(`section[data-slide-id="${slide.id}"]`);
        expect(section, "the slide is mounted").not.toBeNull();
        const text = visibleStrings(section as HTMLElement);
        const found = ENGLISH_UI_WORDS.filter((word) => WORD(word).test(text));
        expect({ slide: slide.id, found }).toEqual({ slide: slide.id, found: [] });
      });
    }
  }

  it("has a Russian text that differs from the English one for every help topic and Guide section", () => {
    const untranslated = (Object.keys(DICTIONARIES.en) as TranslationKey[])
      .filter((key) => key.startsWith("help.") && /\.(short|body)$/.test(key))
      .filter((key) => DICTIONARIES.ru[key] === DICTIONARIES.en[key]);
    expect(untranslated).toEqual([]);
    for (const { anchor } of GUIDE_SECTIONS) {
      expect(GUIDE.ru[anchor].body).not.toBe(GUIDE.en[anchor].body);
      expect(GUIDE.ru[anchor].title).not.toBe(GUIDE.en[anchor].title);
    }
  });

  it("explains a refusal in Russian without appending the backend's English sentence", async () => {
    const { describeProcessError } = await import("@/lib/processErrors");
    const { translate } = await import("@/i18n/translate");
    const t = (key: TranslationKey) => translate("ru", key);
    const text = describeProcessError(t, { code: "protected", message: "it is protected" });
    expect(text).not.toMatch(/[A-Za-z]{4,}/);
  });
});
