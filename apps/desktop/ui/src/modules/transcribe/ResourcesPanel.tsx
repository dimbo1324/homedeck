import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes } from "@/lib/format";
import { processLabel } from "@/lib/transcribe/codes";
import { formatPercentValue } from "@/lib/transcribe/format";
import { HISTORY_CAPACITY } from "@/lib/transcribe/runState";
import { useTranscribeRun } from "@/store/transcribe/run";
import { Panel } from "@/ui/layout";
import { Sparkline } from "@/ui/Sparkline";

interface GaugeProps {
  label: string;
  value: string;
  detail?: string;
  history: Array<number | null>;
  variant?: "mint" | "indigo";
  testId: string;
}

function Gauge({ label, value, detail, history, variant = "mint", testId }: GaugeProps) {
  return (
    <div className="tx-gauge" data-variant={variant} data-testid={testId}>
      <div className="flex items-baseline justify-between gap-2">
        <span className="eyebrow">{label}</span>
        <span className="num text-[length:var(--text-lg)] font-medium">{value}</span>
      </div>
      <Sparkline values={history} capacity={HISTORY_CAPACITY} label={label} />
      {detail && <span className="num text-[length:var(--text-xs)] text-fg-3">{detail}</span>}
    </div>
  );
}

export function ResourcesPanel() {
  const t = useT();
  const language = useLanguage();
  const resources = useTranscribeRun((state) => state.resources);
  const jobs = useTranscribeRun((state) => state.view.jobs);
  const sample = resources.latest;
  const total = sample?.memory_total_bytes ?? null;
  const available = sample?.memory_available_bytes ?? null;
  const used = total !== null && available !== null ? total - available : null;
  const lastOf = (values: Array<number | null>) => values[values.length - 1] ?? null;
  const percentText = (value: number | null) => (value === null ? "–" : formatPercentValue(value));

  return (
    <Panel title={t("transcribe.console.resources")} className="tx-card-indigo min-w-0">
      {!sample ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">
          {t("transcribe.console.resources.wait")}
        </p>
      ) : (
        <div className="flex flex-col gap-3">
          <Gauge
            testId="transcribe-gauge-cpu"
            label={t("transcribe.console.cpu")}
            value={percentText(sample.cpu_percent)}
            detail={t("transcribe.console.cpu.detail", { count: sample.logical_cpus })}
            history={resources.cpu}
          />
          <Gauge
            testId="transcribe-gauge-memory"
            label={t("transcribe.console.memory")}
            value={percentText(lastOf(resources.memory))}
            detail={
              used !== null && total !== null
                ? `${formatBytes(used, language)} / ${formatBytes(total, language)}`
                : undefined
            }
            history={resources.memory}
          />
          {sample.gpu_percent !== null && (
            <Gauge
              testId="transcribe-gauge-gpu"
              variant="indigo"
              label={t("transcribe.console.gpu")}
              value={percentText(sample.gpu_percent)}
              detail={
                sample.gpu_memory_bytes !== null
                  ? formatBytes(sample.gpu_memory_bytes, language)
                  : undefined
              }
              history={resources.gpu}
            />
          )}
          <table className="tx-table" aria-label={t("transcribe.console.processes")}>
            <thead>
              <tr>
                <th>{t("transcribe.console.processes.job")}</th>
                <th>{t("transcribe.console.processes.kind")}</th>
                <th className="text-right">{t("transcribe.console.cpu")}</th>
                <th className="text-right">{t("transcribe.console.memory")}</th>
              </tr>
            </thead>
            <tbody>
              {sample.processes.map((process) => (
                <tr key={`${process.job}-${process.pid}`} data-testid="transcribe-process">
                  <td className="truncate">
                    {jobs.find((job) => job.job === process.job)?.name ?? `#${process.job}`}
                  </td>
                  <td>{processLabel(t, process.kind)}</td>
                  <td className="num text-right">{percentText(process.cpu_percent)}</td>
                  <td className="num text-right">
                    {process.memory_bytes === null
                      ? "–"
                      : formatBytes(process.memory_bytes, language)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}
