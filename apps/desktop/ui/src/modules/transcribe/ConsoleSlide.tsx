import { Terminal } from "lucide-react";

import { useT } from "@/i18n/useT";
import { useTranscribeRun } from "@/store/transcribe/run";
import { EmptyState, Panel } from "@/ui/layout";

import { JobsPanel } from "./JobsPanel";
import { LogPanel } from "./LogPanel";
import { OverallPanel } from "./OverallPanel";
import { ResourcesPanel } from "./ResourcesPanel";

export function ConsoleSlide() {
  const t = useT();
  const idle = useTranscribeRun((state) => state.phase === "idle");

  if (idle) {
    return (
      <Panel>
        <EmptyState icon={Terminal} title={t("transcribe.console.none")} />
      </Panel>
    );
  }

  return (
    <div className="flex flex-col gap-4" data-testid="transcribe-console">
      <OverallPanel />
      <JobsPanel />
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
        <LogPanel />
        <ResourcesPanel />
      </div>
    </div>
  );
}
