import { ArrowDownToLine } from "lucide-react";
import { memo, useCallback, useLayoutEffect, useRef, useState } from "react";

import { useT } from "@/i18n/useT";
import { stageLabel } from "@/lib/transcribe/codes";
import { formatLogTime } from "@/lib/transcribe/format";
import type { LogLine } from "@/lib/transcribe/runState";
import { useTranscribeRun } from "@/store/transcribe/run";
import { Panel } from "@/ui/layout";

const STICK_TOLERANCE_PX = 24;

const LogRow = memo(function LogRow({ line, jobName }: { line: LogLine; jobName: string | null }) {
  const t = useT();
  const text =
    line.stage !== null
      ? t("transcribe.log.stage", { stage: stageLabel(t, line.stage) })
      : (line.message ?? "");
  return (
    <div className="tx-log-line" data-level={line.level} data-testid="transcribe-log-line">
      <span className="tx-log-time">{formatLogTime(line.at)}</span>
      <span className="tx-log-job" title={jobName ?? undefined}>
        {jobName ?? "–"}
      </span>
      <span className="tx-log-text">{text}</span>
    </div>
  );
});

export function LogPanel() {
  const t = useT();
  const log = useTranscribeRun((state) => state.view.log);
  const jobs = useTranscribeRun((state) => state.view.jobs);
  const scroller = useRef<HTMLDivElement | null>(null);
  const stuck = useRef(true);
  const [following, setFollowing] = useState(true);

  const onScroll = useCallback(() => {
    const element = scroller.current;
    if (!element) return;
    const atBottom =
      element.scrollHeight - element.scrollTop - element.clientHeight <= STICK_TOLERANCE_PX;
    stuck.current = atBottom;
    setFollowing(atBottom);
  }, []);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (element && stuck.current) element.scrollTop = element.scrollHeight;
  }, [log]);

  const jumpToLatest = () => {
    const element = scroller.current;
    if (!element) return;
    element.scrollTop = element.scrollHeight;
    stuck.current = true;
    setFollowing(true);
  };

  const nameOf = (job: number | null) =>
    job === null ? null : (jobs.find((entry) => entry.job === job)?.name ?? `#${job}`);

  return (
    <Panel
      title={t("transcribe.console.log")}
      subtitle={t("transcribe.console.log.zone")}
      className="min-w-0"
      actions={
        !following ? (
          <button type="button" className="btn btn-sm" onClick={jumpToLatest}>
            <ArrowDownToLine className="size-3.5" aria-hidden />
            {t("transcribe.console.log.latest")}
          </button>
        ) : undefined
      }
    >
      <div
        ref={scroller}
        role="log"
        aria-label={t("transcribe.console.log")}
        className="tx-log selectable"
        data-following={following}
        onScroll={onScroll}
      >
        {log.length === 0 ? (
          <p className="p-3 text-fg-3">{t("transcribe.console.log.empty")}</p>
        ) : (
          log.map((line) => <LogRow key={line.id} line={line} jobName={nameOf(line.job)} />)
        )}
      </div>
    </Panel>
  );
}
