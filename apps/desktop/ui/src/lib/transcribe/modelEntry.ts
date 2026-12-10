import type { TranscribeModelEntry } from "@/api/types";

import { isLanguageCode } from "./languages";

const MODEL_ID = /^[a-z0-9][a-z0-9._-]*$/;
const MODEL_ID_MAX = 64;
const REPOSITORY = /^[A-Za-z0-9][A-Za-z0-9._-]*\/[A-Za-z0-9][A-Za-z0-9._-]*$/;
const SHA256 = /^[0-9a-fA-F]{64}$/;
const FILE_SUFFIXES = [".gguf", ".bin"];

export interface ModelDraft {
  id: string;
  title: string;
  backend: string;
  engineBackend: string;
  repo: string;
  file: string;
  revision: string;
  sha256: string;
  languages: string;
  hotwords: boolean;
  approxRamMb: string;
  license: string;
  minEngine: string;
  notes: string;
}

export type ModelDraftField =
  | "id"
  | "title"
  | "backend"
  | "engineBackend"
  | "repo"
  | "file"
  | "sha256"
  | "languages"
  | "approxRamMb"
  | "license";

export const emptyModelDraft = (): ModelDraft => ({
  id: "",
  title: "",
  backend: "",
  engineBackend: "",
  repo: "",
  file: "",
  revision: "",
  sha256: "",
  languages: "",
  hotwords: false,
  approxRamMb: "",
  license: "",
  minEngine: "",
  notes: "",
});

export function parseLanguages(text: string): string[] {
  return text
    .split(/[\s,;]+/)
    .map((code) => code.trim().toLowerCase())
    .filter(Boolean);
}

/** The same checks the Rust catalog applies, so a bad entry is refused before it is sent. */
export function validateModelDraft(draft: ModelDraft): ModelDraftField[] {
  const problems: ModelDraftField[] = [];
  const id = draft.id.trim();
  if (!MODEL_ID.test(id) || id.length > MODEL_ID_MAX) problems.push("id");
  if (!draft.title.trim()) problems.push("title");
  if (!draft.backend.trim()) problems.push("backend");
  if (!draft.engineBackend.trim()) problems.push("engineBackend");
  if (!REPOSITORY.test(draft.repo.trim())) problems.push("repo");
  const file = draft.file.trim();
  const suffixOk = FILE_SUFFIXES.some(
    (suffix) => file.endsWith(suffix) && file.length > suffix.length,
  );
  if (!suffixOk || file.includes("/") || file.includes("\\")) problems.push("file");
  if (draft.sha256.trim() !== "" && !SHA256.test(draft.sha256.trim())) problems.push("sha256");
  if (!parseLanguages(draft.languages).every(isLanguageCode)) problems.push("languages");
  const ram = Number(draft.approxRamMb);
  if (!Number.isInteger(ram) || ram <= 0) problems.push("approxRamMb");
  if (!draft.license.trim()) problems.push("license");
  return problems;
}

export function draftToEntry(draft: ModelDraft): TranscribeModelEntry {
  const languages = parseLanguages(draft.languages);
  const entry: TranscribeModelEntry = {
    id: draft.id.trim(),
    title: draft.title.trim(),
    backend: draft.backend.trim(),
    engine_backend: draft.engineBackend.trim(),
    source: { repo: draft.repo.trim(), file: draft.file.trim() },
    hotwords: draft.hotwords,
    approx_ram_mb: Number(draft.approxRamMb),
    license: draft.license.trim(),
  };
  if (draft.revision.trim()) entry.source.revision = draft.revision.trim();
  if (draft.sha256.trim()) entry.sha256 = draft.sha256.trim().toLowerCase();
  if (languages.length > 0) entry.languages = languages;
  if (draft.minEngine.trim()) entry.min_engine = draft.minEngine.trim();
  if (draft.notes.trim()) entry.notes = draft.notes.trim();
  return entry;
}
