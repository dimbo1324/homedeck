import { useEffect } from "react";

import {
  onAiFinished,
  onDiskFinished,
  onDiskProgress,
  onExportFinished,
  onExportProgress,
  onInventoryFinished,
  onInventoryProgress,
  onSanitizeFinished,
  onSingleFileFinished,
  onSingleFileProgress,
  onTranscribeCompare,
  onTranscribeCompareFinished,
  onTranscribeEvent,
  onTranscribeFinished,
  onTranscribeResources,
  onTranscribeUpdate,
  onTranscribeUpdateFinished,
  onWatchChanged,
  onWatchDegraded,
  onWindowDragDrop,
  type Unlisten,
} from "@/api/client";
import { copyText } from "@/lib/clipboard";
import { formatWatchSummary } from "@/lib/watchSummary";
import { MODULES } from "@/modules/registry";
import { resolveActive } from "@/modules/resolve";
import { receiveDiskFinished, receiveDiskProgress } from "@/store/disk";
import { receiveInventoryFinished, receiveInventoryProgress } from "@/store/inventory";
import { receiveAiFinished } from "@/store/pack/aiRun";
import { receiveArchiveFinished, receiveArchiveProgress } from "@/store/pack/archiveRun";
import { openProjectAt, useSession } from "@/store/pack/session";
import { receiveSingleFileFinished, receiveSingleFileProgress } from "@/store/pack/singleFileRun";
import { receiveSanitizeFinished, setSterileSource, useSterile } from "@/store/pack/sterileRun";
import { usePreferences } from "@/store/preferences";
import { useShell } from "@/store/shell";
import { navigate } from "@/store/navigation";
import {
  receiveTranscribeCompare,
  receiveTranscribeCompareFinished,
} from "@/store/transcribe/compare";
import {
  receiveTranscribeEvent,
  receiveTranscribeFinished,
  receiveTranscribeResources,
} from "@/store/transcribe/run";
import { addPaths, loadTranscribeSetup } from "@/store/transcribe/setup";
import {
  receiveTranscribeUpdate,
  receiveTranscribeUpdateFinished,
} from "@/store/transcribe/updates";
import { pushToast } from "@/store/toasts";

/** Where a drop right now goes: the Sterile copy's source while that slide is on screen,
 * the transcription list while its module is, otherwise it opens a project. */
function dropDestination(): "sterile" | "transcribe" | "project" {
  const { activeModule, slideByModule } = usePreferences.getState();
  const { module, slideIndex } = resolveActive(MODULES, activeModule, slideByModule);
  if (module.id === "transcribe") return "transcribe";
  return module.id === "pack" && module.slides[slideIndex]?.id === "sterile"
    ? "sterile"
    : "project";
}

function onWatch(paths: string[], truncated: boolean): void {
  useSession.setState({ watchChangedPaths: paths });
  if (paths.length === 0) return;
  pushToast("info", truncated ? "watch.changedTruncated" : "watch.changed", {
    params: { count: paths.length },
  });
  const { config, project } = useSession.getState();
  if (config?.watch_clipboard_auto_update !== true) return;
  // Reported either way: the user asked for the clipboard to be updated.
  void copyText(formatWatchSummary(paths, project?.root ?? null, truncated)).then((copied) =>
    pushToast(copied ? "success" : "warning", copied ? "watch.copied" : "watch.copyFailed"),
  );
}

/** Subscribes every backend event and returns one function that drops them all, even
 * subscriptions still being registered when it is called. */
export function subscribeBackendEvents(): () => void {
  let disposed = false;
  const unlisteners: Unlisten[] = [];
  const keep = (pending: Promise<Unlisten>) =>
    void pending.then((unlisten) => (disposed ? unlisten() : unlisteners.push(unlisten)));

  keep(onExportProgress(receiveArchiveProgress));
  keep(onExportFinished(receiveArchiveFinished));
  keep(onSingleFileProgress(receiveSingleFileProgress));
  keep(onSingleFileFinished(receiveSingleFileFinished));
  keep(onSanitizeFinished(receiveSanitizeFinished));
  keep(onAiFinished(receiveAiFinished));
  keep(onDiskProgress(receiveDiskProgress));
  keep(onDiskFinished(receiveDiskFinished));
  keep(onInventoryProgress(receiveInventoryProgress));
  keep(onInventoryFinished(receiveInventoryFinished));
  keep(onTranscribeEvent(receiveTranscribeEvent));
  keep(onTranscribeResources(receiveTranscribeResources));
  keep(onTranscribeFinished(receiveTranscribeFinished));
  keep(onTranscribeCompare(receiveTranscribeCompare));
  keep(onTranscribeCompareFinished(receiveTranscribeCompareFinished));
  keep(onTranscribeUpdate(receiveTranscribeUpdate));
  keep(onTranscribeUpdateFinished(receiveTranscribeUpdateFinished));
  keep(onWatchChanged((event) => onWatch(event.changed_paths, event.truncated)));
  keep(
    onWatchDegraded((event) =>
      pushToast("warning", "watch.degraded", { detail: event.directory ?? undefined }),
    ),
  );
  keep(
    onWindowDragDrop((phase, paths) => {
      const destination = dropDestination();
      const sterile = destination === "sterile";
      if (phase === "enter") {
        if (!(sterile && useSterile.getState().running)) {
          useShell.getState().setDropTarget(destination);
        }
        return;
      }
      useShell.getState().setDropTarget(null);
      if (destination === "transcribe") {
        if (phase === "drop" && paths.length > 0) {
          void loadTranscribeSetup().then(() => addPaths(paths));
          navigate("transcribe", "files");
        }
        return;
      }
      // One root only: picking one of several dropped paths would be a guess.
      const dropped = phase === "drop" ? paths[0] : undefined;
      if (!dropped) return;
      if (sterile) {
        if (!useSterile.getState().running) setSterileSource(dropped);
      } else {
        void openProjectAt(dropped);
      }
    }),
  );

  return () => {
    disposed = true;
    for (const unlisten of unlisteners) unlisten();
  };
}

/** Subscribed once, at the root, so a run started on one slide keeps reporting while the
 * user is on another — or in another module. */
export function useBackendEvents(enabled: boolean): void {
  useEffect(() => (enabled ? subscribeBackendEvents() : undefined), [enabled]);
}
