import { Square } from "lucide-react";
import { useState } from "react";

import { useT } from "@/i18n/useT";
import { formatClock, formatOptionalClock, formatPercentValue } from "@/lib/transcribe/format";
import { overallFigures } from "@/lib/transcribe/runState";
import { cancelRun, useTranscribeRun } from "@/store/transcribe/run";
import { ConfirmDialog } from "@/ui/Dialog";
import { Panel, Stat, StatRow } from "@/ui/layout";

import { SegmentBar } from "./SegmentBar";
import { useClock } from "./useClock";

export function OverallPanel() {
  const t = useT();
  const view = useTranscribeRun((state) => state.view);
  const phase = useTranscribeRun((state) => state.phase);
  const startedAt = useTranscribeRun((state) => state.startedAt);
  const cancelling = useTranscribeRun((state) => state.cancelling);
  const [confirming, setConfirming] = useState(false);
  const running = phase === "running";
  const now = useClock(running);
  const figures = overallFigures(view);
  const elapsed =
    running && startedAt !== null ? (now - startedAt) / 1000 : (view.overall?.elapsed_secs ?? 0);

  return (
    <Panel
      title={t("transcribe.console.overall")}
      className="tx-hero"
      actions={
        <button
          type="button"
          className="btn btn-danger btn-sm"
          disabled={!running || cancelling}
          onClick={() => setConfirming(true)}
        >
          <Square className="size-3" aria-hidden />
          {cancelling ? t("transcribe.cancelling") : t("transcribe.cancel")}
        </button>
      }
    >
      <div className="flex items-baseline gap-3">
        <span className="num tx-big" data-testid="transcribe-percent">
          {formatPercentValue(figures.donePercent)}
        </span>
        <span className="text-[length:var(--text-sm)] text-fg-3">
          {t("transcribe.console.remaining", {
            percent: formatPercentValue(figures.remainingPercent),
          })}
        </span>
      </div>
      <SegmentBar
        jobs={view.jobs}
        donePercent={figures.donePercent}
        label={t("transcribe.console.bar")}
      />
      <StatRow>
        <Stat label={t("transcribe.console.elapsed")} value={formatClock(elapsed)} />
        <Stat
          label={t("transcribe.console.eta")}
          value={formatOptionalClock(view.overall?.eta_secs ?? null)}
          hint={t("transcribe.console.eta.hint")}
        />
        <Stat
          label={t("transcribe.console.jobsDone")}
          value={`${figures.done} / ${figures.total}`}
          tone="accent"
        />
        <Stat
          label={t("transcribe.console.jobsRunning")}
          value={figures.running}
          tone={figures.running > 0 ? "accent" : "neutral"}
        />
        <Stat
          label={t("transcribe.console.jobsFailed")}
          value={figures.failed}
          tone={figures.failed > 0 ? "danger" : "neutral"}
        />
      </StatRow>
      {confirming && (
        <ConfirmDialog
          title={t("transcribe.cancel.title")}
          confirmLabel={t("transcribe.cancel.confirm")}
          cancelLabel={t("transcribe.cancel.keep")}
          danger
          onConfirm={() => {
            setConfirming(false);
            void cancelRun();
          }}
          onCancel={() => setConfirming(false)}
        >
          {t("transcribe.cancel.text")}
        </ConfirmDialog>
      )}
    </Panel>
  );
}
