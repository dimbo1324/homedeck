import type { Language, TranscribeToolsStatus } from "@/api/types";

export const PRIMARY_LANGUAGES: ReadonlyArray<string> = ["ru", "en", "de", "es", "pt"];

const LANGUAGE_CODE = /^[a-z]{2}$/;

export function isLanguageCode(value: string): boolean {
  return LANGUAGE_CODE.test(value);
}

/** The five main languages first, then every other language an installed model covers. */
export function languageCodes(status: TranscribeToolsStatus | null): string[] {
  const extra = new Set<string>();
  for (const model of status?.models ?? []) {
    if (!model.present) continue;
    for (const code of model.languages ?? []) {
      if (!PRIMARY_LANGUAGES.includes(code)) extra.add(code);
    }
  }
  return [...PRIMARY_LANGUAGES, ...[...extra].sort()];
}

export function languageName(code: string, interfaceLanguage: Language): string {
  try {
    const name = new Intl.DisplayNames([interfaceLanguage], { type: "language" }).of(code);
    if (name && name !== code) {
      return name.charAt(0).toLocaleUpperCase(interfaceLanguage) + name.slice(1);
    }
  } catch {
    return code;
  }
  return code;
}
