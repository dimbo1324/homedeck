import { ExternalLink, FileAudio, FolderOpen } from "lucide-react";

import { openFile } from "@/api/client";
import type { TranscribeJobResult, TranscribeReport } from "@/api/types";
import { useT } from "@/i18n/useT";
import { describeCommandError } from "@/lib/commandErrors";
import { codeText, describeJobError, warningText } from "@/lib/transcribe/codes";
import {
  elapsedBetween,
  formatClock,
  formatIsoUtc,
  formatOptionalClock,
} from "@/lib/transcribe/format";
import { revealPath } from "@/store/reveal";
import { useTranscribeRun } from "@/store/transcribe/run";
import { reportError } from "@/store/toasts";
import { Badge, Callout, EmptyState, Panel, Stat, StatRow, type Tone } from "@/ui/layout";

const STATUS_TONE: Record<TranscribeJobResult["status"], Tone> = {
  done: "success",
  failed: "danger",
  skipped: "neutral",
  cancelled: "warning",
};

function folderOf(path: string): string {
  const cut = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return cut > 0 ? path.slice(0, cut) : path;
}

function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

function JobResult({ result, name }: { result: TranscribeJobResult; name: string }) {
  const t = useT();
  const failure = result.error_code
    ? describeJobError(t, result.error_code, result.error)
    : result.error;
  const folder = result.outputs[0] ? folderOf(result.outputs[0].path) : null;
  return (
    <li className="tx-result-job" data-testid="transcribe-result-job">
      <div className="flex flex-wrap items-center gap-2">
        <FileAudio className="size-3.5 text-fg-3" aria-hidden />
        <span className="min-w-0 flex-1 truncate font-medium" title={name}>
          {name}
        </span>
        <Badge tone={STATUS_TONE[result.status]}>
          {codeText(t, "transcribe.status", result.status)}
        </Badge>
        <span className="num text-[length:var(--text-xs)] text-fg-3">
          {formatOptionalClock(result.duration_secs)} · {formatClock(result.elapsed_secs)}
        </span>
      </div>
      {failure && <Callout tone="danger">{failure}</Callout>}
      {result.warnings.map((warning) => (
        <Callout key={warning} tone="warning">
          {warningText(t, warning)}
        </Callout>
      ))}
      {result.outputs.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {result.outputs.map((output) => (
            <button
              key={output.path}
              type="button"
              className="btn btn-sm"
              title={output.path}
              onClick={() =>
                void openFile(output.path).catch((error: unknown) =>
                  reportError("result.openFailed", error),
                )
              }
            >
              <ExternalLink className="size-3" aria-hidden />
              {t("transcribe.result.openKind", { kind: t(`transcribe.output.${output.kind}`) })}
            </button>
          ))}
          {folder && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => revealPath(folder)}
            >
              <FolderOpen className="size-3" aria-hidden />
              {t("transcribe.result.revealJob")}
            </button>
          )}
        </div>
      )}
      {result.outputs.length > 0 && (
        <span className="num selectable text-[length:var(--text-2xs)] text-fg-3">
          {result.outputs.map((output) => baseName(output.path)).join(" · ")}
        </span>
      )}
    </li>
  );
}

function ReportBody({ report }: { report: TranscribeReport }) {
  const t = useT();
  const names = useTranscribeRun((state) => state.view.jobs);
  const count = (status: TranscribeJobResult["status"]) =>
    report.jobs.filter((job) => job.status === status).length;
  const elapsed = elapsedBetween(report.started_utc, report.finished_utc);

  return (
    <div className="flex flex-col gap-4" data-testid="transcribe-result">
      {report.cancelled && <Callout tone="warning">{t("transcribe.result.cancelled")}</Callout>}
      <StatRow>
        <Stat
          label={t("transcribe.status.done")}
          value={count("done")}
          tone={count("done") > 0 ? "success" : "neutral"}
        />
        <Stat
          label={t("transcribe.status.failed")}
          value={count("failed")}
          tone={count("failed") > 0 ? "danger" : "neutral"}
        />
        <Stat label={t("transcribe.status.skipped")} value={count("skipped")} />
        <Stat label={t("transcribe.status.cancelled")} value={count("cancelled")} />
        <Stat
          label={t("transcribe.result.elapsed")}
          value={elapsed === null ? "–" : formatClock(elapsed)}
        />
      </StatRow>
      <p className="num text-[length:var(--text-xs)] text-fg-3">
        {t("transcribe.result.started", { time: formatIsoUtc(report.started_utc) })} ·{" "}
        {t("transcribe.result.finished", { time: formatIsoUtc(report.finished_utc) })}
      </p>
      {report.batch_folder && (
        <Panel title={t("transcribe.result.folder")}>
          <div className="flex flex-wrap items-center gap-3">
            <span
              className="num selectable min-w-0 flex-1 break-all text-[length:var(--text-xs)]"
              data-testid="transcribe-batch-folder"
            >
              {report.batch_folder}
            </span>
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => revealPath(report.batch_folder ?? "")}
            >
              <FolderOpen className="size-3.5" aria-hidden />
              {t("transcribe.result.open")}
            </button>
          </div>
        </Panel>
      )}
      <Panel title={t("transcribe.result.jobs")}>
        <ul className="flex flex-col gap-3">
          {report.jobs.map((job) => (
            <JobResult
              key={job.job}
              result={job}
              name={names.find((entry) => entry.job === job.job)?.name ?? `#${job.job}`}
            />
          ))}
        </ul>
      </Panel>
    </div>
  );
}

export function ResultSlide() {
  const t = useT();
  const report = useTranscribeRun((state) => state.report);
  const failure = useTranscribeRun((state) => state.failure);
  const finished = useTranscribeRun((state) => state.phase === "finished");

  if (!finished) {
    return (
      <Panel>
        <EmptyState icon={FileAudio} title={t("transcribe.result.none")} />
      </Panel>
    );
  }
  if (!report) {
    return (
      <Callout tone="danger">
        {(failure ? describeCommandError(t, failure) : "") || t("transcribe.result.failed")}
      </Callout>
    );
  }
  return <ReportBody report={report} />;
}
