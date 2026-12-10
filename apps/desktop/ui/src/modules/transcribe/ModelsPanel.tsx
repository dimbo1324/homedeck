import { RotateCcw, Trash2 } from "lucide-react";

import { removeLocalTranscribeModel } from "@/api/client";
import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes } from "@/lib/format";
import { layerLabel, modelProblemLabel } from "@/lib/transcribe/codes";
import { reportError } from "@/store/toasts";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import { applyStatus, useTranscribeSetup } from "@/store/transcribe/setup";
import { rollback, useTranscribeUpdates } from "@/store/transcribe/updates";
import { Badge, Panel } from "@/ui/layout";

function LanguagesCell({ languages }: { languages: string[] | null }) {
  const t = useT();
  if (languages === null) return <>{t("transcribe.models.allLanguages")}</>;
  return <span className="num">{languages.join(", ")}</span>;
}

export function ModelsPanel() {
  const t = useT();
  const language = useLanguage();
  const status = useTranscribeSetup((state) => state.status);
  const toolsDir = useTranscribeSetup((state) => state.settings.tools_dir);
  const rollingBack = useTranscribeUpdates((state) => state.rollingBack);
  const busy = useTranscribeBusy();
  if (!status) return null;

  const remove = async (id: string) => {
    try {
      applyStatus(await removeLocalTranscribeModel(id, toolsDir));
    } catch (error) {
      reportError("transcribe.models.removeFailed", error);
    }
  };

  return (
    <Panel title={t("transcribe.components.models")} help="transcribe.layers">
      <div className="overflow-x-auto">
        <table className="tx-table" aria-label={t("transcribe.components.models")}>
          <thead>
            <tr>
              <th>{t("transcribe.models.title")}</th>
              <th>{t("transcribe.models.layer")}</th>
              <th>{t("transcribe.models.state")}</th>
              <th className="text-right">{t("transcribe.models.size")}</th>
              <th>{t("transcribe.models.languages")}</th>
              <th>{t("transcribe.models.license")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {status.models.map((model) => (
              <tr key={model.id} data-testid="transcribe-model">
                <td>
                  <div className="font-medium">{model.title}</div>
                  <div className="num text-[length:var(--text-2xs)] text-fg-3">{model.id}</div>
                </td>
                <td>
                  <Badge tone={model.layer === "local" ? "accent" : "neutral"}>
                    {layerLabel(t, model.layer)}
                  </Badge>
                </td>
                <td>
                  {model.present ? (
                    model.compatible ? (
                      <Badge tone="success">{t("transcribe.models.ready")}</Badge>
                    ) : (
                      <Badge tone="warning">
                        {model.problem
                          ? modelProblemLabel(t, model.problem)
                          : t("transcribe.models.incompatible")}
                      </Badge>
                    )
                  ) : (
                    <Badge>{t("transcribe.models.notInstalled")}</Badge>
                  )}
                </td>
                <td className="num text-right">
                  {model.size_bytes === null ? "–" : formatBytes(model.size_bytes, language)}
                </td>
                <td>
                  <LanguagesCell languages={model.languages} />
                </td>
                <td>{model.license}</td>
                <td>
                  <div className="flex justify-end gap-1">
                    {model.has_previous && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={busy || rollingBack !== null}
                        onClick={() => void rollback({ kind: "file", id: model.id })}
                      >
                        <RotateCcw className="size-3" aria-hidden />
                        {t("transcribe.components.rollback")}
                      </button>
                    )}
                    {model.layer === "local" && (
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        disabled={busy}
                        aria-label={t("transcribe.models.remove", { title: model.title })}
                        title={t("transcribe.models.remove", { title: model.title })}
                        onClick={() => void remove(model.id)}
                      >
                        <Trash2 className="size-3" aria-hidden />
                        {t("transcribe.models.removeShort")}
                      </button>
                    )}
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Panel>
  );
}

export function CompanionsPanel() {
  const t = useT();
  const language = useLanguage();
  const status = useTranscribeSetup((state) => state.status);
  if (!status) return null;
  return (
    <Panel title={t("transcribe.components.companions")}>
      <ul className="flex flex-col">
        {status.companions.map((companion) => (
          <li key={companion.id} className="tx-row" data-testid="transcribe-companion">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{companion.title}</span>
                <Badge>{t(`transcribe.companion.${companion.role}`)}</Badge>
                <Badge>{layerLabel(t, companion.layer)}</Badge>
              </div>
              <div className="num text-[length:var(--text-xs)] text-fg-3">
                {companion.size_bytes === null ? "–" : formatBytes(companion.size_bytes, language)}
                {` · ${companion.license}`}
              </div>
            </div>
            <Badge tone={companion.present ? "success" : "warning"}>
              {companion.present
                ? t("transcribe.components.installed")
                : t("transcribe.components.missing")}
            </Badge>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
