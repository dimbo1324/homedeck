import { useT } from "@/i18n/useT";
import { codeText, describeJobError, stageLabel, warningText } from "@/lib/transcribe/codes";
import { formatPercentValue } from "@/lib/transcribe/format";
import { isTerminalStage, type JobView, PIPELINE } from "@/lib/transcribe/runState";
import { useTranscribeRun } from "@/store/transcribe/run";
import { Badge, Panel } from "@/ui/layout";

function Pipeline({ job }: { job: JobView }) {
  const t = useT();
  const finished = job.stage === "done";
  return (
    <ol className="tx-pipeline" aria-label={t("transcribe.console.pipeline")}>
      {PIPELINE.map((stage, index) => {
        const state =
          finished || index < job.reached
            ? "done"
            : index === job.reached && !isTerminalStage(job.stage)
              ? "active"
              : index === job.reached && job.stage === "failed"
                ? "failed"
                : "todo";
        return (
          <li key={stage} className="tx-pip" data-state={state} title={stageLabel(t, stage)} />
        );
      })}
    </ol>
  );
}

function deviceBadge(t: ReturnType<typeof useT>, job: JobView): string | null {
  const used = job.result?.device_used;
  if (used === "cpu" || job.cpuFallback) return t("transcribe.device.cpu");
  if (used === "auto") return t("transcribe.device.gpu");
  return null;
}

function JobRow({ job }: { job: JobView }) {
  const t = useT();
  const warnings = job.result?.warnings ?? [];
  const device = deviceBadge(t, job);
  const failed = job.stage === "failed" || job.stage === "cancelled" || job.stage === "skipped";
  const reason = job.result?.error_code
    ? describeJobError(t, job.result.error_code, job.result.error)
    : null;
  return (
    <li
      className="tx-job"
      data-state={job.stage}
      data-testid="transcribe-job"
      aria-label={job.name}
    >
      <div className="min-w-0">
        <div className="truncate text-[length:var(--text-sm)] font-medium" title={job.name}>
          {job.name}
        </div>
        <div className="truncate text-[length:var(--text-xs)] text-fg-3">{job.modelTitle}</div>
      </div>
      <div className="flex min-w-0 flex-col gap-1">
        <Pipeline job={job} />
        <span className="text-[length:var(--text-xs)] text-fg-2" data-testid="transcribe-job-stage">
          {stageLabel(t, job.stage)}
        </span>
      </div>
      <span className="num w-12 text-right text-[length:var(--text-sm)]">
        {formatPercentValue(job.percent)}
      </span>
      <div className="flex min-w-0 flex-wrap items-center justify-end gap-1">
        {device && <Badge tone="accent">{device}</Badge>}
        {warnings.length > 0 && (
          <span title={warnings.map((warning) => warningText(t, warning)).join("\n")}>
            <Badge tone="warning">
              {t("transcribe.console.warnings", { count: warnings.length })}
            </Badge>
          </span>
        )}
        {failed && (
          <span title={reason ?? undefined}>
            <Badge tone={job.stage === "failed" ? "danger" : "neutral"}>
              {codeText(t, "transcribe.status", job.stage)}
            </Badge>
          </span>
        )}
      </div>
    </li>
  );
}

export function JobsPanel() {
  const t = useT();
  const jobs = useTranscribeRun((state) => state.view.jobs);
  return (
    <Panel title={t("transcribe.console.jobs")}>
      <ul className="flex flex-col" aria-label={t("transcribe.console.jobs")}>
        {jobs.map((job) => (
          <JobRow key={job.job} job={job} />
        ))}
      </ul>
    </Panel>
  );
}
