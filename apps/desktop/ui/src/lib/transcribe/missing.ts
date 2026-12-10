import type { TranscribeToolsStatus } from "@/api/types";
import type { TranslationKey } from "@/i18n/translate";

/** What keeps a run from starting, one sentence key per missing part. */
export function missingParts(status: TranscribeToolsStatus): TranslationKey[] {
  const missing: TranslationKey[] = [];
  if (!status.engines.some((engine) => engine.executable !== null)) {
    missing.push("transcribe.missing.engine");
  }
  if (status.ffmpeg.path === null || status.ffprobe.path === null) {
    missing.push("transcribe.missing.ffmpeg");
  }
  if (!status.models.some((model) => model.present && model.compatible)) {
    missing.push("transcribe.missing.model");
  }
  if (status.companions.some((companion) => !companion.present)) {
    missing.push("transcribe.missing.companion");
  }
  if (!status.tools_dir_ascii) missing.push("transcribe.missing.ascii");
  return missing;
}
