import { RotateCcw } from "lucide-react";

import { useT } from "@/i18n/useT";
import { toolsSourceLabel } from "@/lib/transcribe/codes";
import { chooseToolsFolder, setToolsFolder, useTranscribeSetup } from "@/store/transcribe/setup";
import { rollback, useTranscribeUpdates } from "@/store/transcribe/updates";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import { PathField } from "@/ui/controls";
import { Badge, Callout, Panel } from "@/ui/layout";

export function ToolsFolderPanel() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  const busy = useTranscribeBusy();
  if (!status) return null;
  return (
    <Panel title={t("transcribe.components.folder")} help="transcribe.toolsFolder">
      <PathField
        label={t("transcribe.components.folder.path")}
        path={status.tools_dir}
        placeholder=""
        changeLabel={t("common.change")}
        onChange={() => void chooseToolsFolder()}
        resetLabel={
          status.tools_dir_source === "setting"
            ? t("transcribe.components.folder.reset")
            : undefined
        }
        onReset={() => void setToolsFolder(null)}
        disabled={busy}
        note={t("transcribe.components.folder.source", {
          source: toolsSourceLabel(t, status.tools_dir_source),
        })}
      />
      {!status.tools_dir_ascii && (
        <Callout tone="warning">{t("transcribe.components.folder.ascii")}</Callout>
      )}
      {status.catalog_problems.length > 0 && (
        <Callout tone="warning">
          <p className="font-medium">{t("transcribe.components.catalogProblems")}</p>
          <ul className="list-disc pl-5">
            {status.catalog_problems.map((problem) => (
              <li key={problem}>{problem}</li>
            ))}
          </ul>
        </Callout>
      )}
    </Panel>
  );
}

export function EnginesPanel() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  const rollingBack = useTranscribeUpdates((state) => state.rollingBack);
  const busy = useTranscribeBusy();
  if (!status) return null;
  return (
    <Panel title={t("transcribe.components.engines")} help="transcribe.engines">
      <ul className="flex flex-col">
        {status.engines.map((engine) => (
          <li key={engine.build} className="tx-row" data-testid="transcribe-engine">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{t(`transcribe.engine.${engine.build}`)}</span>
                <Badge tone={engine.executable ? "success" : "neutral"}>
                  {engine.executable
                    ? t("transcribe.components.installed")
                    : t("transcribe.components.missing")}
                </Badge>
                {engine.executable && (
                  <Badge tone="accent">
                    {engine.managed
                      ? t("transcribe.components.managed")
                      : t("transcribe.components.handMade")}
                  </Badge>
                )}
              </div>
              <div className="num text-[length:var(--text-xs)] text-fg-3">
                {engine.version ?? "–"}
                {engine.previous_version &&
                  ` · ${t("transcribe.components.previous", { version: engine.previous_version })}`}
                {engine.backends.length > 0 && ` · ${engine.backends.join(", ")}`}
              </div>
              {engine.problem && (
                <div className="text-[length:var(--text-xs)] text-warning">{engine.problem}</div>
              )}
            </div>
            {engine.previous_version && (
              <button
                type="button"
                className="btn btn-sm"
                disabled={busy || rollingBack !== null}
                onClick={() => void rollback({ kind: "engine", build: engine.build })}
              >
                <RotateCcw className="size-3" aria-hidden />
                {t("transcribe.components.rollback")}
              </button>
            )}
          </li>
        ))}
      </ul>
    </Panel>
  );
}

export function ExternalToolsPanel() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  if (!status) return null;
  const rows: Array<[string, string | null, string | null]> = [
    [t("transcribe.components.ffmpeg"), status.ffmpeg.path, status.ffmpeg.version],
    [t("transcribe.components.ffprobe"), status.ffprobe.path, status.ffprobe.version],
    [t("transcribe.components.pdfBrowser"), status.pdf_browser, null],
  ];
  return (
    <Panel title={t("transcribe.components.external")}>
      <ul className="flex flex-col">
        {rows.map(([name, path, version]) => (
          <li key={name} className="tx-row">
            <div className="min-w-0 flex-1">
              <div className="font-medium">{name}</div>
              <div
                className="num selectable truncate text-[length:var(--text-xs)] text-fg-3"
                title={path ?? undefined}
              >
                {path ?? t("transcribe.components.missing")}
                {version && ` · ${version}`}
              </div>
            </div>
            <Badge tone={path ? "success" : "warning"}>
              {path ? t("transcribe.components.found") : t("transcribe.components.missing")}
            </Badge>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
