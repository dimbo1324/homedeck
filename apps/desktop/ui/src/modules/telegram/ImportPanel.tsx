// The move from the Python ChatImport: its settings, its library and its archive folder are
// read, shown, and only then taken over. Its session is never read; the person signs in again.
import { useT } from "@/i18n/useT";
import { applyImport, previewImport, useTelegramUpkeep } from "@/store/telegram/upkeep";
import { Callout, Field, Panel } from "@/ui/layout";

export function ImportPanel() {
  const t = useT();
  const working = useTelegramUpkeep((state) => state.working);
  const folder = useTelegramUpkeep((state) => state.importFolder);
  const preview = useTelegramUpkeep((state) => state.importPreview);
  return (
    <Panel title={t("telegram.import.title")} help="telegram.import">
      <div className="flex max-w-[52rem] flex-col gap-3" data-testid="telegram-import">
        <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.import.text")}</p>
        <Field
          htmlFor="telegram-import-folder"
          label={t("telegram.import.folder")}
          hint={t("telegram.import.folder.hint")}
        >
          <input
            id="telegram-import-folder"
            className="input num"
            value={folder}
            disabled={working}
            onChange={(event) =>
              useTelegramUpkeep.setState({ importFolder: event.target.value, importPreview: null })
            }
          />
        </Field>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="btn btn-sm"
            disabled={working}
            onClick={() => void previewImport()}
          >
            {t("telegram.import.preview")}
          </button>
          {preview !== null && !preview.applied && (
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={working}
              onClick={() => void applyImport()}
            >
              {t("telegram.import.apply")}
            </button>
          )}
        </div>
        {preview !== null && (
          <Callout tone={preview.applied ? "success" : "neutral"}>
            <span className="selectable block">
              {t("telegram.import.from", { path: preview.source })}
            </span>
            <span className="block">
              {t("telegram.import.settings", { count: preview.imported.length })}
            </span>
            {preview.api_hash && <span className="block">{t("telegram.import.apiHash")}</span>}
            {preview.library !== null && (
              <span className="block">
                {preview.library_kept
                  ? t("telegram.import.libraryKept")
                  : t("telegram.import.library", { count: preview.library_entries })}
              </span>
            )}
            {preview.archive_root !== null && (
              <span className="selectable block">
                {t("telegram.import.archive", { path: preview.archive_root })}
              </span>
            )}
            {preview.skipped.map((skip) => (
              <span key={skip.key} className="block text-fg-3">
                {t("telegram.import.skipped", { key: skip.key, reason: skip.reason })}
              </span>
            ))}
            <span className="block">{t("telegram.import.session")}</span>
            {preview.applied && (
              <span className="block font-medium">{t("telegram.import.done")}</span>
            )}
          </Callout>
        )}
      </div>
    </Panel>
  );
}
