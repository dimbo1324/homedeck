import { isTerminalStage, type JobView } from "@/lib/transcribe/runState";

function segmentState(job: JobView): string {
  if (job.stage === "queued") return "queued";
  if (!isTerminalStage(job.stage)) return "running";
  return job.stage;
}

function segmentFill(job: JobView): number {
  if (job.stage === "queued") return 0;
  return job.stage === "done" || job.stage === "failed" ? 100 : job.percent;
}

interface SegmentBarProps {
  jobs: ReadonlyArray<JobView>;
  donePercent: number;
  label: string;
}

/** One segment per job, like the slide indicators of the product video. */
export function SegmentBar({ jobs, donePercent, label }: SegmentBarProps) {
  return (
    <div
      className="tx-segbar"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(donePercent)}
    >
      {jobs.length === 0 ? (
        <div className="tx-seg" data-state="queued">
          <div className="tx-seg-fill" style={{ width: `${donePercent}%` }} />
        </div>
      ) : (
        jobs.map((job) => (
          <div key={job.job} className="tx-seg" data-state={segmentState(job)} data-testid="tx-seg">
            <div className="tx-seg-fill" style={{ width: `${segmentFill(job)}%` }} />
          </div>
        ))
      )}
    </div>
  );
}
