// Comparing models on one short fragment of one recording, and recording which model a
// language should use afterwards.
import { create } from "zustand";

import { cancelTranscribeRun, pickMediaFiles, startModelComparison } from "@/api/client";
import type {
  CommandError,
  TranscribeCompareEventPayload,
  TranscribeCompareFinishedEvent,
  TranscribeCompareReport,
  TranscribeCompareResult,
} from "@/api/types";
import { eventFailure } from "@/lib/commandErrors";
import { createRunChannel } from "@/lib/runChannel";
import { reportError } from "@/store/toasts";

import { patchSettings, useTranscribeSetup } from "./setup";

export const DEFAULT_FRAGMENT_SECS = 30;

export interface CompareState {
  input: string | null;
  language: string;
  startSecs: number;
  fragmentSecs: number;
  models: string[];
  running: boolean;
  cancelling: boolean;
  current: { index: number; total: number; modelId: string } | null;
  results: TranscribeCompareResult[];
  report: TranscribeCompareReport | null;
  failure: CommandError | null;
}

const initial = (): CompareState => ({
  input: null,
  language: "",
  startSecs: 0,
  fragmentSecs: DEFAULT_FRAGMENT_SECS,
  models: [],
  running: false,
  cancelling: false,
  current: null,
  results: [],
  report: null,
  failure: null,
});

export const useTranscribeCompare = create<CompareState>()(() => initial());

const channel = createRunChannel<TranscribeCompareEventPayload, TranscribeCompareFinishedEvent>();

export function resetTranscribeCompare(): void {
  channel.reset();
  useTranscribeCompare.setState(initial());
}

export function patchCompare(patch: Partial<CompareState>): void {
  useTranscribeCompare.setState(patch);
}

export function toggleCompareModel(id: string): void {
  useTranscribeCompare.setState((state) => ({
    models: state.models.includes(id)
      ? state.models.filter((entry) => entry !== id)
      : [...state.models, id],
  }));
}

export async function chooseRecording(): Promise<void> {
  const [first] = await pickMediaFiles();
  if (first) useTranscribeCompare.setState({ input: first });
}

function applyEvent(event: TranscribeCompareEventPayload): void {
  if (event.kind === "started") {
    useTranscribeCompare.setState({
      current: { index: event.index, total: event.total, modelId: event.model_id },
    });
    return;
  }
  useTranscribeCompare.setState((state) => ({
    results: [...state.results.filter((r) => r.model_id !== event.result.model_id), event.result],
  }));
}

function applyFinished(event: TranscribeCompareFinishedEvent): void {
  useTranscribeCompare.setState({
    running: false,
    cancelling: false,
    current: null,
    report: event.result,
    results: event.result?.results ?? useTranscribeCompare.getState().results,
    failure: event.ok ? null : (eventFailure(event) ?? { message: "" }),
  });
}

export function receiveTranscribeCompare(event: TranscribeCompareEventPayload): void {
  for (const accepted of channel.accept(event)) applyEvent(accepted);
}

export function receiveTranscribeCompareFinished(event: TranscribeCompareFinishedEvent): void {
  const accepted = channel.acceptFinal(event);
  if (accepted) applyFinished(accepted);
}

export async function startCompare(): Promise<void> {
  const state = useTranscribeCompare.getState();
  const setup = useTranscribeSetup.getState();
  if (!state.input || state.running || state.models.length === 0) return;
  useTranscribeCompare.setState({
    running: true,
    cancelling: false,
    current: null,
    results: [],
    report: null,
    failure: null,
  });
  channel.begin();
  try {
    const runId = await startModelComparison({
      input: state.input,
      language: state.language || setup.settings.language,
      start_secs: state.startSecs,
      fragment_secs: state.fragmentSecs,
      models: state.models,
      device: setup.settings.device,
      track: setup.track,
      speech_detection: setup.settings.speech_detection,
      clean_audio: setup.settings.clean_audio,
      tools_dir: setup.settings.tools_dir,
    });
    const adopted = channel.adopt(runId);
    for (const event of adopted.progress) applyEvent(event);
    if (adopted.final) applyFinished(adopted.final);
  } catch (error) {
    channel.reset();
    useTranscribeCompare.setState({ running: false });
    reportError("transcribe.compare.startFailed", error);
  }
}

export async function cancelCompare(): Promise<void> {
  const runId = channel.runId;
  if (!runId) return;
  useTranscribeCompare.setState({ cancelling: true });
  try {
    await cancelTranscribeRun(runId);
  } catch (error) {
    useTranscribeCompare.setState({ cancelling: false });
    reportError("transcribe.cancelFailed", error);
  }
}

export function preferModelFor(language: string, modelId: string): void {
  const preferences = useTranscribeSetup.getState().settings.model_preferences;
  patchSettings({ model_preferences: { ...preferences, [language]: modelId } });
}

export function forgetModelFor(language: string): void {
  const preferences = { ...useTranscribeSetup.getState().settings.model_preferences };
  delete preferences[language];
  patchSettings({ model_preferences: preferences });
}
