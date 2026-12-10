// Updating the module's own tools. `checkUpdates` and `applyUpdates` are the only calls
// that reach the network, and each runs only because a person pressed its button.
import { create } from "zustand";

import {
  cancelTranscribeRun,
  checkTranscribeUpdates,
  rollbackTranscribeComponent,
  startTranscribeUpdate,
} from "@/api/client";
import type {
  CommandError,
  TranscribeApplyEvent,
  TranscribeApplyReport,
  TranscribeEngineBuild,
  TranscribeRollbackTarget,
  TranscribeUpdateCheck,
  TranscribeUpdateEventPayload,
  TranscribeUpdateFinishedEvent,
  TranscribeUpdateSelection,
} from "@/api/types";
import { eventFailure } from "@/lib/commandErrors";
import { createRunChannel } from "@/lib/runChannel";
import { pushToast, reportError } from "@/store/toasts";

import { applyStatus, refreshStatus, useTranscribeSetup } from "./setup";

export interface UpdateState {
  check: TranscribeUpdateCheck | null;
  checking: boolean;
  checkFailure: CommandError | null;
  engines: TranscribeEngineBuild[];
  files: string[];
  catalog: boolean;
  applying: boolean;
  cancelling: boolean;
  items: Record<string, TranscribeApplyEvent>;
  order: string[];
  report: TranscribeApplyReport | null;
  failure: CommandError | null;
  rollingBack: string | null;
}

const initial = (): UpdateState => ({
  check: null,
  checking: false,
  checkFailure: null,
  engines: [],
  files: [],
  catalog: false,
  applying: false,
  cancelling: false,
  items: {},
  order: [],
  report: null,
  failure: null,
  rollingBack: null,
});

export const useTranscribeUpdates = create<UpdateState>()(() => initial());

const channel = createRunChannel<TranscribeUpdateEventPayload, TranscribeUpdateFinishedEvent>();

export function resetTranscribeUpdates(): void {
  channel.reset();
  useTranscribeUpdates.setState(initial());
}

const actionable = (state: string): boolean =>
  state === "update_available" || state === "not_installed";

export function defaultSelection(
  check: TranscribeUpdateCheck,
): Pick<UpdateState, "engines" | "files" | "catalog"> {
  return {
    engines: check.engines.filter((entry) => actionable(entry.state)).map((entry) => entry.build),
    files: check.files.filter((entry) => actionable(entry.state)).map((entry) => entry.id),
    catalog: actionable(check.catalog.state),
  };
}

export function selectedCount(state: UpdateState): number {
  return state.engines.length + state.files.length + (state.catalog ? 1 : 0);
}

export async function runCheck(): Promise<void> {
  if (useTranscribeUpdates.getState().checking) return;
  useTranscribeUpdates.setState({
    checking: true,
    checkFailure: null,
    report: null,
    failure: null,
  });
  try {
    const check = await checkTranscribeUpdates(useTranscribeSetup.getState().settings.tools_dir);
    useTranscribeUpdates.setState({ check, checking: false, ...defaultSelection(check) });
  } catch (error) {
    const failure = toFailure(error);
    useTranscribeUpdates.setState({ checking: false, checkFailure: failure });
  }
}

function toFailure(error: unknown): CommandError {
  if (typeof error === "object" && error !== null && "message" in error) {
    return error as CommandError;
  }
  return { message: String(error) };
}

export function toggleEngine(build: TranscribeEngineBuild): void {
  useTranscribeUpdates.setState((state) => ({
    engines: state.engines.includes(build)
      ? state.engines.filter((entry) => entry !== build)
      : [...state.engines, build],
  }));
}

export function toggleFile(id: string): void {
  useTranscribeUpdates.setState((state) => ({
    files: state.files.includes(id)
      ? state.files.filter((entry) => entry !== id)
      : [...state.files, id],
  }));
}

export function toggleCatalog(): void {
  useTranscribeUpdates.setState((state) => ({ catalog: !state.catalog }));
}

function applyItem(event: TranscribeUpdateEventPayload): void {
  useTranscribeUpdates.setState((state) => ({
    items: { ...state.items, [event.item]: event },
    order: state.order.includes(event.item) ? state.order : [...state.order, event.item],
  }));
}

function applyFinished(event: TranscribeUpdateFinishedEvent): void {
  useTranscribeUpdates.setState({
    applying: false,
    cancelling: false,
    report: event.result,
    failure: event.ok ? null : (eventFailure(event) ?? { message: "" }),
    check: null,
  });
  if (!event.ok) pushToast("danger", "transcribe.update.failed");
  void refreshStatus();
}

export function receiveTranscribeUpdate(event: TranscribeUpdateEventPayload): void {
  for (const accepted of channel.accept(event)) applyItem(accepted);
}

export function receiveTranscribeUpdateFinished(event: TranscribeUpdateFinishedEvent): void {
  const accepted = channel.acceptFinal(event);
  if (accepted) applyFinished(accepted);
}

export async function applyUpdates(): Promise<void> {
  const state = useTranscribeUpdates.getState();
  if (!state.check || state.applying || selectedCount(state) === 0) return;
  const selection: TranscribeUpdateSelection = {
    engines: state.engines,
    files: state.files,
    catalog: state.catalog,
  };
  useTranscribeUpdates.setState({
    applying: true,
    cancelling: false,
    items: {},
    order: [],
    report: null,
    failure: null,
  });
  channel.begin();
  try {
    const runId = await startTranscribeUpdate(
      state.check,
      selection,
      useTranscribeSetup.getState().settings.tools_dir,
    );
    const adopted = channel.adopt(runId);
    for (const event of adopted.progress) applyItem(event);
    if (adopted.final) applyFinished(adopted.final);
  } catch (error) {
    channel.reset();
    useTranscribeUpdates.setState({ applying: false });
    reportError("transcribe.update.startFailed", error);
  }
}

export async function cancelUpdate(): Promise<void> {
  const runId = channel.runId;
  if (!runId) return;
  useTranscribeUpdates.setState({ cancelling: true });
  try {
    await cancelTranscribeRun(runId);
  } catch (error) {
    useTranscribeUpdates.setState({ cancelling: false });
    reportError("transcribe.cancelFailed", error);
  }
}

export async function rollback(target: TranscribeRollbackTarget): Promise<void> {
  const key = target.kind === "engine" ? `engine:${target.build}` : `file:${target.id}`;
  useTranscribeUpdates.setState({ rollingBack: key });
  try {
    const status = await rollbackTranscribeComponent(
      target,
      useTranscribeSetup.getState().settings.tools_dir,
    );
    applyStatus(status);
    pushToast("success", "transcribe.rollback.done");
  } catch (error) {
    reportError("transcribe.rollback.failed", error);
  } finally {
    useTranscribeUpdates.setState({ rollingBack: null });
  }
}
