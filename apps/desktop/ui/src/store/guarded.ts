// One shape for an action that disables its buttons while it runs and turns a failure into
// a toast: the knowledge base, the Telegram upkeep and the collector's settings all use it.
import type { TranslationKey } from "@/i18n/translate";
import { reportError } from "@/store/toasts";

/**
 * Runs `run` with `setBusy(true)` around it. A failure is reported under `failureKey` and
 * gives `null`, so the caller only handles success.
 */
export async function guarded<T>(
  setBusy: (busy: boolean) => void,
  failureKey: TranslationKey,
  run: () => Promise<T>,
): Promise<T | null> {
  setBusy(true);
  try {
    return await run();
  } catch (error) {
    reportError(failureKey, error);
    return null;
  } finally {
    setBusy(false);
  }
}
