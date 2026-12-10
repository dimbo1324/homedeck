// The Transcription module's setup: what to transcribe and how. Settings persist through the
// backend; the file list, the one-off model, track and hotwords file belong to this sitting.
import { create } from "zustand";

import {
  pickDirectory,
  pickHotwordsFile,
  pickMediaFiles,
  transcribeDiscover,
  transcribeLoadSettings,
  transcribePlan,
  transcribeSaveSettings,
  transcribeStatus,
} from "@/api/client";
import type {
  TranscribeDiscoveredInput,
  TranscribeOptions,
  TranscribeRunPlan,
  TranscribeSettings,
  TranscribeToolsStatus,
} from "@/api/types";
import {
  buildOptions,
  DEFAULT_SETTINGS,
  type FileChoice,
  modelChoices,
  runnableInputs,
} from "@/lib/transcribe/options";
import { usePreferences } from "@/store/preferences";
import { reportError } from "@/store/toasts";

const SAVE_DELAY_MS = 300;
const PLAN_DELAY_MS = 250;

export interface SetupState {
  settings: TranscribeSettings;
  loaded: boolean;
  status: TranscribeToolsStatus | null;
  statusFailed: boolean;
  roots: string[];
  found: TranscribeDiscoveredInput[];
  discovering: boolean;
  removed: string[];
  choices: Record<string, FileChoice>;
  track: number;
  model: string | null;
  hotwordsFile: string | null;
  plan: TranscribeRunPlan | null;
  planning: boolean;
  planFailed: boolean;
}

const initial = (): SetupState => ({
  settings: { ...DEFAULT_SETTINGS },
  loaded: false,
  status: null,
  statusFailed: false,
  roots: [],
  found: [],
  discovering: false,
  removed: [],
  choices: {},
  track: 0,
  model: null,
  hotwordsFile: null,
  plan: null,
  planning: false,
  planFailed: false,
});

export const useTranscribeSetup = create<SetupState>()(() => initial());

let saveTimer: ReturnType<typeof setTimeout> | null = null;
let planTimer: ReturnType<typeof setTimeout> | null = null;
let loading = false;
let discoverSequence = 0;
let planSequence = 0;

function clearTimers(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  if (planTimer !== null) clearTimeout(planTimer);
  saveTimer = null;
  planTimer = null;
}

export function resetTranscribeSetup(): void {
  clearTimers();
  loading = false;
  discoverSequence += 1;
  planSequence += 1;
  useTranscribeSetup.setState(initial());
}

export function currentInputs(state: SetupState): string[] {
  return runnableInputs(state.found, new Set(state.removed));
}

export function currentOptions(state: SetupState): TranscribeOptions {
  return buildOptions({
    settings: state.settings,
    inputs: currentInputs(state),
    track: state.track,
    model: state.model,
    hotwordsFile: state.hotwordsFile,
    choices: state.choices,
    documentLanguage: usePreferences.getState().language,
  });
}

async function runPlan(): Promise<void> {
  const state = useTranscribeSetup.getState();
  const sequence = ++planSequence;
  if (currentInputs(state).length === 0) {
    useTranscribeSetup.setState({ plan: null, planning: false, planFailed: false });
    return;
  }
  useTranscribeSetup.setState({ planning: true });
  try {
    const plan = await transcribePlan(currentOptions(state));
    if (sequence === planSequence) {
      useTranscribeSetup.setState({ plan, planning: false, planFailed: false });
    }
  } catch {
    if (sequence === planSequence) {
      useTranscribeSetup.setState({ plan: null, planning: false, planFailed: true });
    }
  }
}

export function schedulePlan(): void {
  if (planTimer !== null) clearTimeout(planTimer);
  planTimer = setTimeout(() => {
    planTimer = null;
    void runPlan();
  }, PLAN_DELAY_MS);
}

function scheduleSave(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    saveTimer = null;
    void transcribeSaveSettings(useTranscribeSetup.getState().settings).catch((error: unknown) =>
      reportError("transcribe.saveFailed", error),
    );
  }, SAVE_DELAY_MS);
}

export function patchSettings(patch: Partial<TranscribeSettings>): void {
  useTranscribeSetup.setState((state) => ({ settings: { ...state.settings, ...patch } }));
  scheduleSave();
  schedulePlan();
}

export async function refreshStatus(): Promise<void> {
  try {
    const status = await transcribeStatus(useTranscribeSetup.getState().settings.tools_dir);
    applyStatus(status);
  } catch (error) {
    useTranscribeSetup.setState({ statusFailed: true });
    reportError("transcribe.statusFailed", error);
  }
}

/** A status that came back from a command (rollback, add or remove a model). */
export function applyStatus(status: TranscribeToolsStatus): void {
  useTranscribeSetup.setState((state) => {
    const model =
      state.model !== null &&
      !modelChoices(status, state.settings.language).some((m) => m.id === state.model)
        ? null
        : state.model;
    return { status, statusFailed: false, model };
  });
  schedulePlan();
}

export async function loadTranscribeSetup(): Promise<void> {
  const state = useTranscribeSetup.getState();
  if (loading || (state.loaded && state.status !== null)) return;
  loading = true;
  try {
    if (!state.loaded) {
      const settings = await transcribeLoadSettings();
      useTranscribeSetup.setState({ settings, loaded: true });
    }
    await refreshStatus();
  } catch (error) {
    useTranscribeSetup.setState({ statusFailed: true });
    reportError("transcribe.statusFailed", error);
  } finally {
    loading = false;
  }
}

async function runDiscover(): Promise<void> {
  const state = useTranscribeSetup.getState();
  const sequence = ++discoverSequence;
  if (state.roots.length === 0) {
    useTranscribeSetup.setState({ found: [], discovering: false });
    schedulePlan();
    return;
  }
  useTranscribeSetup.setState({ discovering: true });
  try {
    const discovery = await transcribeDiscover(
      state.roots,
      state.settings.recursive,
      state.track,
      state.settings.tools_dir,
    );
    if (sequence !== discoverSequence) return;
    useTranscribeSetup.setState({ found: discovery.inputs, discovering: false });
  } catch (error) {
    if (sequence !== discoverSequence) return;
    useTranscribeSetup.setState({ discovering: false });
    reportError("transcribe.discoverFailed", error);
  }
  schedulePlan();
}

export function addPaths(paths: string[]): void {
  const added = paths.filter((path) => path && !useTranscribeSetup.getState().roots.includes(path));
  if (added.length === 0) return;
  useTranscribeSetup.setState((state) => ({
    roots: [...state.roots, ...new Set(added)],
    removed: state.removed.filter((path) => !added.includes(path)),
  }));
  void runDiscover();
}

export async function chooseFiles(): Promise<void> {
  addPaths(await pickMediaFiles());
}

export async function chooseFolder(): Promise<void> {
  const folder = await pickDirectory();
  if (folder) addPaths([folder]);
}

export function clearInputs(): void {
  useTranscribeSetup.setState({ roots: [], found: [], removed: [], choices: {} });
  void runDiscover();
}

export function removeInput(path: string): void {
  useTranscribeSetup.setState((state) => ({ removed: [...state.removed, path] }));
  schedulePlan();
}

export function restoreInputs(): void {
  useTranscribeSetup.setState({ removed: [] });
  schedulePlan();
}

export function setChoice(path: string, patch: Partial<FileChoice>): void {
  useTranscribeSetup.setState((state) => {
    const current = state.choices[path] ?? { language: null, track: null };
    return { choices: { ...state.choices, [path]: { ...current, ...patch } } };
  });
  schedulePlan();
}

export function setRecursive(recursive: boolean): void {
  patchSettings({ recursive });
  void runDiscover();
}

export function setLanguage(language: string): void {
  patchSettings({ language });
  const { status, model } = useTranscribeSetup.getState();
  if (model !== null && !modelChoices(status, language).some((entry) => entry.id === model)) {
    useTranscribeSetup.setState({ model: null });
  }
}

export function setModel(model: string | null): void {
  useTranscribeSetup.setState({ model });
  schedulePlan();
}

export function setTrack(track: number): void {
  useTranscribeSetup.setState({ track });
  void runDiscover();
}

export async function chooseHotwordsFile(): Promise<void> {
  const file = await pickHotwordsFile();
  if (file) {
    useTranscribeSetup.setState({ hotwordsFile: file });
    schedulePlan();
  }
}

export function clearHotwordsFile(): void {
  useTranscribeSetup.setState({ hotwordsFile: null });
  schedulePlan();
}

export async function chooseDestination(): Promise<void> {
  const folder = await pickDirectory();
  if (folder) patchSettings({ destination: folder });
}

export async function chooseToolsFolder(): Promise<void> {
  const folder = await pickDirectory();
  if (folder) await setToolsFolder(folder);
}

export async function setToolsFolder(folder: string | null): Promise<void> {
  patchSettings({ tools_dir: folder });
  useTranscribeSetup.setState({ status: null });
  await refreshStatus();
}
