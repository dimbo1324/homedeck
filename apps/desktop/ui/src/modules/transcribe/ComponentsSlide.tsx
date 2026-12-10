import { useEffect } from "react";

import { useT } from "@/i18n/useT";
import { useSlideActive } from "@/modules/slideContext";
import { loadTranscribeSetup, useTranscribeSetup } from "@/store/transcribe/setup";
import { Callout } from "@/ui/layout";

import { AddModelPanel } from "./AddModelPanel";
import { ComparePanel, ModelPreferencesPanel } from "./ComparePanel";
import { CompanionsPanel, ModelsPanel } from "./ModelsPanel";
import { EnginesPanel, ExternalToolsPanel, ToolsFolderPanel } from "./ToolsPanel";
import { UpdatesPanel } from "./UpdatesPanel";

export function ComponentsSlide() {
  const t = useT();
  const active = useSlideActive();
  const failed = useTranscribeSetup((state) => state.statusFailed);
  const loaded = useTranscribeSetup((state) => state.status !== null);
  useEffect(() => {
    if (active) void loadTranscribeSetup();
  }, [active]);

  return (
    <div className="flex flex-col gap-4" data-testid="transcribe-components">
      {failed && <Callout tone="danger">{t("transcribe.statusFailed")}</Callout>}
      {!loaded && !failed && (
        <p className="text-[length:var(--text-sm)] text-fg-3">
          {t("transcribe.components.loading")}
        </p>
      )}
      <ToolsFolderPanel />
      <div className="grid gap-4 lg:grid-cols-2">
        <EnginesPanel />
        <ExternalToolsPanel />
      </div>
      <ModelsPanel />
      <CompanionsPanel />
      <UpdatesPanel />
      <AddModelPanel />
      <ModelPreferencesPanel />
      <ComparePanel />
    </div>
  );
}
