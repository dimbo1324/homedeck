// One transcription run: `transcribe:event` folded into a view, `transcribe:resources`
// folded into short histories, and exactly one `transcribe:finished`.
import { create } from "zustand";

import { cancelTranscribeRun, startTranscription } from "@/api/client";
import type {
  CommandError,
  TranscribeEventPayload,
  TranscribeFinishedEvent,
  TranscribeReport,
  TranscribeResourcesEvent,
} from "@/api/types";
import { eventFailure } from "@/lib/commandErrors";
import {
  applyRunEvent,
  applySample,
  emptyResources,
  emptyRunView,
  type ResourceView,
  type RunView,
} from "@/lib/transcribe/runState";
import { createRunChannel } from "@/lib/runChannel";
import { navigate } from "@/store/navigation";
import { reportError } from "@/store/toasts";

import { currentOptions, useTranscribeSetup } from "./setup";

export type RunPhase = "idle" | "running" | "finished";

export interface RunState {
  phase: RunPhase;
  view: RunView;
  resources: ResourceView;
  startedAt: number | null;
  cancelling: boolean;
  report: TranscribeReport | null;
  failure: CommandError | null;
  runId: string | null;
}

const initial = (): RunState => ({
  phase: "idle",
  view: emptyRunView(),
  resources: emptyResources(),
  startedAt: null,
  cancelling: false,
  report: null,
  failure: null,
  runId: null,
});

export const useTranscribeRun = create<RunState>()(() => initial());

const channel = createRunChannel<TranscribeEventPayload, TranscribeFinishedEvent>();

export function resetTranscribeRun(): void {
  channel.reset();
  useTranscribeRun.setState(initial());
}

function applyEvent(event: TranscribeEventPayload): void {
  useTranscribeRun.setState((state) => ({
    view: applyRunEvent(state.view, event, Date.now()),
  }));
}

function applyFinished(event: TranscribeFinishedEvent): void {
  const failure = event.ok && event.result ? null : (eventFailure(event) ?? { message: "" });
  useTranscribeRun.setState({
    phase: "finished",
    cancelling: false,
    report: event.result,
    failure,
    runId: null,
  });
  navigate("transcribe", "result");
}

export function receiveTranscribeEvent(event: TranscribeEventPayload): void {
  for (const accepted of channel.accept(event)) applyEvent(accepted);
}

export function receiveTranscribeResources(event: TranscribeResourcesEvent): void {
  if (event.run_id !== channel.runId) return;
  useTranscribeRun.setState((state) => ({
    resources: applySample(state.resources, event.sample),
  }));
}

export function receiveTranscribeFinished(event: TranscribeFinishedEvent): void {
  const accepted = channel.acceptFinal(event);
  if (accepted) applyFinished(accepted);
}

export async function startRun(): Promise<void> {
  const options = currentOptions(useTranscribeSetup.getState());
  useTranscribeRun.setState({
    ...initial(),
    phase: "running",
    startedAt: Date.now(),
  });
  navigate("transcribe", "console");
  channel.begin();
  try {
    const runId = await startTranscription(options);
    const adopted = channel.adopt(runId);
    useTranscribeRun.setState({ runId: adopted.final ? null : runId });
    for (const event of adopted.progress) applyEvent(event);
    if (adopted.final) applyFinished(adopted.final);
  } catch (error) {
    channel.reset();
    useTranscribeRun.setState({ ...initial() });
    reportError("transcribe.startFailed", error);
    navigate("transcribe", "files");
  }
}

export async function cancelRun(): Promise<void> {
  const runId = channel.runId;
  if (!runId) return;
  useTranscribeRun.setState({ cancelling: true });
  try {
    await cancelTranscribeRun(runId);
  } catch (error) {
    useTranscribeRun.setState({ cancelling: false });
    reportError("transcribe.cancelFailed", error);
  }
}
