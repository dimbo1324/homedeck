import { Play } from "lucide-react";
import { useEffect } from "react";

import { useT } from "@/i18n/useT";
import { formatClock } from "@/lib/transcribe/format";
import { missingParts } from "@/lib/transcribe/missing";
import { isPlannable } from "@/lib/transcribe/options";
import { useSlideActive } from "@/modules/slideContext";
import { navigate } from "@/store/navigation";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import { startRun } from "@/store/transcribe/run";
import { loadTranscribeSetup, useTranscribeSetup } from "@/store/transcribe/setup";
import { Callout } from "@/ui/layout";

import { InputPanel } from "./InputPanel";
import { OutputPanel } from "./OutputPanel";
import { RecognitionPanel } from "./RecognitionPanel";

function Readiness() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  const failed = useTranscribeSetup((state) => state.statusFailed);
  if (failed) return <Callout tone="danger">{t("transcribe.statusFailed")}</Callout>;
  if (!status || status.ready) return null;
  const missing = missingParts(status);
  return (
    <Callout tone="warning">
      <p className="font-medium">{t("transcribe.notReady")}</p>
      {missing.length > 0 && (
        <ul className="mt-1 list-disc pl-5" data-testid="transcribe-missing">
          {missing.map((key) => (
            <li key={key}>{t(key)}</li>
          ))}
        </ul>
      )}
      <button
        type="button"
        className="btn btn-sm mt-2"
        onClick={() => navigate("transcribe", "components")}
      >
        {t("transcribe.openComponents")}
      </button>
    </Callout>
  );
}

function StartBar() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  const plan = useTranscribeSetup((state) => state.plan);
  const planning = useTranscribeSetup((state) => state.planning);
  const planFailed = useTranscribeSetup((state) => state.planFailed);
  const hasFiles = useTranscribeSetup((state) => state.found.length > 0);
  const busy = useTranscribeBusy();
  const plannable = isPlannable(plan);
  const ready = status?.ready === true;
  const total = plan?.jobs.reduce((sum, job) => sum + (job.duration_secs ?? 0), 0) ?? 0;

  let note: string | null = null;
  if (!ready) note = t("transcribe.start.notReady");
  else if (!hasFiles) note = t("transcribe.start.noFiles");
  else if (planning && !plan) note = t("transcribe.planning");
  else if (planFailed) note = t("transcribe.planFailed");
  else if (!plannable) note = t("transcribe.start.nothingToDo");
  else if (busy) note = t("transcribe.start.busy");

  return (
    <div className="flex flex-wrap items-center gap-3">
      <button
        type="button"
        className="btn btn-primary tx-start"
        disabled={!ready || !plannable || busy}
        onClick={() => void startRun()}
      >
        <Play className="size-3.5" aria-hidden />
        {t("transcribe.start")}
      </button>
      {plan && plannable && (
        <span
          className="num text-[length:var(--text-sm)] text-fg-2"
          data-testid="transcribe-summary"
        >
          {t("transcribe.summary", { count: plan.jobs.length, duration: formatClock(total) })}
          {plan.rejected.length > 0 &&
            ` · ${t("transcribe.summary.rejected", { count: plan.rejected.length })}`}
        </span>
      )}
      {note && <span className="text-[length:var(--text-xs)] text-fg-3">{note}</span>}
    </div>
  );
}

export function FilesSlide() {
  const active = useSlideActive();
  useEffect(() => {
    if (active) void loadTranscribeSetup();
  }, [active]);

  return (
    <div className="flex flex-col gap-4" data-testid="transcribe-files-slide">
      <Readiness />
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]">
        <InputPanel />
        <div className="flex min-w-0 flex-col gap-4">
          <RecognitionPanel />
          <OutputPanel />
        </div>
      </div>
      <StartBar />
    </div>
  );
}
