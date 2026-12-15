// The Models slide: profiles, keys and the assistant's settings. A key is typed into a field
// that lives in the component, handed to `storeKey` and forgotten; nothing here ever holds one.
import { create } from "zustand";

import {
  assistantClearKey,
  assistantClearSentLog,
  assistantDeleteProfile,
  assistantListModels,
  assistantLoadSettings,
  assistantPresets,
  assistantSaveProfile,
  assistantSaveSettings,
  assistantSelectProfile,
  assistantSetKey,
  loadGlobalSettings,
  saveGlobalSettings,
} from "@/api/client";
import type { AssistantSettings, ProviderProfile } from "@/api/types";
import { pushToast, reportError } from "@/store/toasts";

import { refreshStatus } from "./chat";

export interface AssistantModelsState {
  settings: AssistantSettings | null;
  presets: ProviderProfile[];
  /** The profile being edited, apart from the saved one until it is saved. */
  draft: ProviderProfile | null;
  models: Record<string, string[]>;
  busy: boolean;
}

const initial: AssistantModelsState = {
  settings: null,
  presets: [],
  draft: null,
  models: {},
  busy: false,
};

export const useAssistantModels = create<AssistantModelsState>()(() => ({ ...initial }));

export function resetAssistantModels(): void {
  useAssistantModels.setState({ ...initial });
}

async function guarded<T>(
  work: () => Promise<T>,
  failure: Parameters<typeof reportError>[0],
): Promise<T | null> {
  useAssistantModels.setState({ busy: true });
  try {
    return await work();
  } catch (error) {
    reportError(failure, error);
    return null;
  } finally {
    useAssistantModels.setState({ busy: false });
  }
}

export async function loadModelsSlide(): Promise<void> {
  const [settings, presets] = await Promise.all([
    guarded(assistantLoadSettings, "assistant.slide.models"),
    guarded(assistantPresets, "assistant.slide.models"),
  ]);
  useAssistantModels.setState((state) => ({
    settings: settings ?? state.settings,
    presets: presets ?? state.presets,
    draft:
      state.draft ??
      settings?.profiles.find((profile) => profile.id === settings.active_profile) ??
      null,
  }));
  await refreshStatus();
}

export function editProfile(profile: ProviderProfile | null): void {
  useAssistantModels.setState({ draft: profile ? structuredClone(profile) : null });
}

export function changeDraft(change: Partial<ProviderProfile>): void {
  useAssistantModels.setState((state) =>
    state.draft ? { draft: { ...state.draft, ...change } } : state,
  );
}

export function addProfile(from: ProviderProfile | null): void {
  const settings = useAssistantModels.getState().settings;
  const taken = new Set(settings?.profiles.map((profile) => profile.id));
  let id = from?.id ?? "profile";
  for (let n = 2; taken.has(id); n += 1) id = `${from?.id ?? "profile"}-${n}`;
  editProfile(
    from
      ? { ...from, id }
      : {
          id,
          kind: "openai_compatible",
          display_name: "",
          base_url: "https://",
          model: "",
          key_required: true,
          supports_tools: "auto",
          context_tokens: 32000,
          max_output_tokens: 2000,
          max_tokens_field: "max_tokens",
          extra_headers: [],
        },
  );
}

function adopt(settings: AssistantSettings | null, keepDraft = true): void {
  if (!settings) return;
  useAssistantModels.setState((state) => ({
    settings,
    draft: keepDraft ? state.draft : null,
  }));
  void refreshStatus();
}

export async function saveDraft(): Promise<boolean> {
  const draft = useAssistantModels.getState().draft;
  if (!draft) return false;
  const saved = await guarded(() => assistantSaveProfile(draft), "assistant.models.save");
  adopt(saved);
  if (saved) pushToast("success", "assistant.models.saved");
  return saved !== null;
}

export async function activateProfile(id: string): Promise<void> {
  adopt(await guarded(() => assistantSelectProfile(id), "assistant.models.use"));
}

export async function deleteProfile(id: string): Promise<void> {
  const settings = await guarded(() => assistantDeleteProfile(id), "assistant.models.delete");
  adopt(settings, false);
  useAssistantModels.setState((state) => ({
    draft:
      settings?.profiles.find((profile) => profile.id === settings.active_profile) ?? state.draft,
  }));
}

export async function storeKey(profileId: string, key: string): Promise<boolean> {
  const stored = await guarded(() => assistantSetKey(profileId, key), "assistant.models.key.set");
  await refreshStatus();
  return stored === true;
}

export async function clearKey(profileId: string): Promise<void> {
  await guarded(() => assistantClearKey(profileId), "assistant.models.key.clear");
  await refreshStatus();
}

/** The provider's own list of models; also proves the address and the key work. */
export async function loadModelList(profileId: string): Promise<boolean> {
  const list = await guarded(() => assistantListModels(profileId), "assistant.models.loadModels");
  if (!list) return false;
  useAssistantModels.setState((state) => ({ models: { ...state.models, [profileId]: list } }));
  pushToast("success", "assistant.models.modelsLoaded", { params: { count: list.length } });
  return true;
}

export async function saveSettings(settings: AssistantSettings): Promise<void> {
  const saved = await guarded(
    () => assistantSaveSettings(settings),
    "assistant.models.saveSettings",
  );
  adopt(saved);
  if (saved) pushToast("success", "assistant.models.saved");
}

export async function clearSentLog(): Promise<void> {
  const done = await guarded(async () => {
    await assistantClearSentLog();
    return true;
  }, "assistant.models.sent.clear");
  if (done) pushToast("success", "assistant.models.sent.cleared");
}

/** The one switch of every network AI, kept with the rest of homedeck's settings. */
export async function allowSending(allowed: boolean): Promise<void> {
  const done = await guarded(async () => {
    const config = await loadGlobalSettings();
    await saveGlobalSettings({ ...config, ai_api_enabled: allowed });
    return true;
  }, "assistant.models.switch");
  if (done) await refreshStatus();
}
