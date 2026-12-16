import type {
  AssistantPseudonym,
  AssistantConversation,
  AssistantConversationInfo,
  AssistantEvent,
  AssistantFinished,
  AssistantSentEntry,
  AssistantSettings,
  AssistantStatus,
  ProviderProfile,
} from "../types";
import { call, on } from "./core";

export const assistantStatus = (): Promise<AssistantStatus> => call("assistant_status");

export const assistantLoadSettings = (): Promise<AssistantSettings> =>
  call("assistant_load_settings");

export const assistantPresets = (): Promise<ProviderProfile[]> => call("assistant_presets");

export const assistantSaveSettings = (settings: AssistantSettings): Promise<AssistantSettings> =>
  call("assistant_save_settings", { settings });

export const assistantSaveProfile = (profile: ProviderProfile): Promise<AssistantSettings> =>
  call("assistant_save_profile", { profile });

export const assistantSelectProfile = (profileId: string): Promise<AssistantSettings> =>
  call("assistant_select_profile", { profileId });

export const assistantDeleteProfile = (profileId: string): Promise<AssistantSettings> =>
  call("assistant_delete_profile", { profileId });

/** Hands a key to the credential store. Answers whether one is stored; never returns it. */
export const assistantSetKey = (profileId: string, key: string): Promise<boolean> =>
  call("assistant_set_key", { profileId, key });

export const assistantClearKey = (profileId: string): Promise<boolean> =>
  call("assistant_clear_key", { profileId });

export const assistantListModels = (profileId: string): Promise<string[]> =>
  call("assistant_list_models", { profileId });

/** Starts an answer and returns its run id; progress arrives as events. */
export const assistantSend = (
  question: string,
  conversationId: string | null,
  pinnedPeriod: string | null,
): Promise<string> => call("assistant_send", { question, conversationId, pinnedPeriod });

export const assistantCancel = (runId: string): Promise<void> =>
  call("assistant_cancel", { runId });

export const assistantConversations = (
  search: string | null,
): Promise<AssistantConversationInfo[]> => call("assistant_conversations", { search });

export const assistantConversation = (conversationId: string): Promise<AssistantConversation> =>
  call("assistant_conversation", { conversationId });

export const assistantRenameConversation = (conversationId: string, title: string): Promise<void> =>
  call("assistant_rename_conversation", { conversationId, title });

export const assistantDeleteConversation = (conversationId: string): Promise<void> =>
  call("assistant_delete_conversation", { conversationId });

export const assistantSentLog = (conversationId: string): Promise<AssistantSentEntry[]> =>
  call("assistant_sent_log", { conversationId });

export const assistantClearSentLog = (): Promise<void> => call("assistant_clear_sent_log");

/** The names behind the conversation's pseudonyms, for this screen; never sent anywhere. */
export const assistantPseudonyms = (conversationId: string): Promise<AssistantPseudonym[]> =>
  call("assistant_pseudonyms", { conversationId });

export const onAssistantEvent = (handler: (event: AssistantEvent) => void) =>
  on("assistant:event", handler);

export const onAssistantFinished = (handler: (event: AssistantFinished) => void) =>
  on("assistant:finished", handler);
