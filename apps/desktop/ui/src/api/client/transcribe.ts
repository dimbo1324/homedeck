import type {
  TranscribeCompareEventPayload,
  TranscribeCompareFinishedEvent,
  TranscribeCompareOptions,
  TranscribeDiscovery,
  TranscribeEventPayload,
  TranscribeFinishedEvent,
  TranscribeModelEntry,
  TranscribeOptions,
  TranscribeResourcesEvent,
  TranscribeRollbackTarget,
  TranscribeRunPlan,
  TranscribeSettings,
  TranscribeToolsStatus,
  TranscribeUpdateCheck,
  TranscribeUpdateEventPayload,
  TranscribeUpdateFinishedEvent,
  TranscribeUpdateSelection,
} from "../types";
import { call, on } from "./core";

export const transcribeLoadSettings = (): Promise<TranscribeSettings> =>
  call("transcribe_load_settings");
export const transcribeSaveSettings = (settings: TranscribeSettings): Promise<void> =>
  call("transcribe_save_settings", { settings });

/** Reads the tools folder, the catalog and the machine; never the network. */
export const transcribeStatus = (toolsDir: string | null): Promise<TranscribeToolsStatus> =>
  call("transcribe_status", { toolsDir });

export const transcribeDiscover = (
  inputs: string[],
  recursive: boolean,
  track: number,
  toolsDir: string | null,
): Promise<TranscribeDiscovery> =>
  call("transcribe_discover", { inputs, recursive, track, toolsDir });

export const transcribePlan = (options: TranscribeOptions): Promise<TranscribeRunPlan> =>
  call("transcribe_plan", { options });

export const startTranscription = (options: TranscribeOptions): Promise<string> =>
  call("start_transcription", { options });

/** Cancels a transcription, a comparison or an update by its run id. */
export const cancelTranscribeRun = (runId: string): Promise<void> =>
  call("cancel_transcribe_run", { runId });

export const onTranscribeEvent = (handler: (event: TranscribeEventPayload) => void) =>
  on("transcribe:event", handler);
export const onTranscribeResources = (handler: (event: TranscribeResourcesEvent) => void) =>
  on("transcribe:resources", handler);
export const onTranscribeFinished = (handler: (event: TranscribeFinishedEvent) => void) =>
  on("transcribe:finished", handler);

export const startModelComparison = (options: TranscribeCompareOptions): Promise<string> =>
  call("start_model_comparison", { options });
export const onTranscribeCompare = (handler: (event: TranscribeCompareEventPayload) => void) =>
  on("transcribe:compare", handler);
export const onTranscribeCompareFinished = (
  handler: (event: TranscribeCompareFinishedEvent) => void,
) => on("transcribe:compare-finished", handler);

/** The only calls that reach the network, and only because a person pressed a button. */
export const checkTranscribeUpdates = (toolsDir: string | null): Promise<TranscribeUpdateCheck> =>
  call("check_transcribe_updates", { toolsDir });
export const startTranscribeUpdate = (
  check: TranscribeUpdateCheck,
  selection: TranscribeUpdateSelection,
  toolsDir: string | null,
): Promise<string> => call("start_transcribe_update", { check, selection, toolsDir });
export const onTranscribeUpdate = (handler: (event: TranscribeUpdateEventPayload) => void) =>
  on("transcribe:update", handler);
export const onTranscribeUpdateFinished = (
  handler: (event: TranscribeUpdateFinishedEvent) => void,
) => on("transcribe:update-finished", handler);

export const rollbackTranscribeComponent = (
  target: TranscribeRollbackTarget,
  toolsDir: string | null,
): Promise<TranscribeToolsStatus> => call("rollback_transcribe_component", { target, toolsDir });

export const addLocalTranscribeModel = (
  entry: TranscribeModelEntry,
  toolsDir: string | null,
): Promise<TranscribeToolsStatus> => call("add_local_transcribe_model", { entry, toolsDir });
export const removeLocalTranscribeModel = (
  id: string,
  toolsDir: string | null,
): Promise<TranscribeToolsStatus> => call("remove_local_transcribe_model", { id, toolsDir });
