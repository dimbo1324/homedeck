// Mirrors of the assistant's payloads (`dto/assistant.rs` and the types of `homedeck-ai`,
// `homedeck-assistant`). snake_case, as serde writes. A key never appears: only whether one is
// stored. An answer's text was written by a model and is shown through the safe renderer only.

export type ProviderKind = "openai_compatible" | "anthropic" | "demo";
export type ToolSupport = "auto" | "yes" | "no";
export type MaxTokensField = "max_tokens" | "max_completion_tokens";
export type PeriodPolicy = "ask" | "default";

export interface ProviderProfile {
  id: string;
  kind: ProviderKind;
  display_name: string;
  base_url: string;
  model: string;
  key_required: boolean;
  supports_tools: ToolSupport;
  context_tokens: number;
  max_output_tokens: number;
  max_tokens_field: MaxTokensField;
  extra_headers: Array<[string, string]>;
}

export interface AssistantProfileView extends ProviderProfile {
  key_stored: boolean;
  /** The data would leave this computer. */
  cloud: boolean;
  /** Where a request would go; null for the demo. */
  host: string | null;
}

export interface AssistantStatus {
  /** `Config.ai_api_enabled`, the one switch of every network AI. */
  enabled: boolean;
  active_profile: string;
  profiles: AssistantProfileView[];
  busy: boolean;
}

export interface AssistantSettings {
  schema: number;
  active_profile: string;
  profiles: ProviderProfile[];
  period: { policy: PeriodPolicy; default: string; week_start: string; time_zone: string };
  privacy: {
    mask_phones_and_emails: boolean;
    max_snippet_chars: number;
    max_results_per_call: number;
  };
  limits: {
    max_rounds: number;
    max_calls_per_round: number;
    tool_output_tokens: number;
    context_share: number;
    answer_timeout_seconds: number;
  };
  sent_log: { enabled: boolean; retention_days: number; max_megabytes: number };
}

export interface AssistantToolStep {
  name: string;
  arguments: unknown;
  summary: string;
  outcome: string;
  is_error: boolean;
  hits: number;
}

export type AssistantEventKind =
  | { kind: "started"; conversation_id: string }
  | { kind: "delta"; text: string }
  | { kind: "tool_started"; name: string }
  | { kind: "tool"; step: AssistantToolStep }
  | { kind: "period_required" }
  | { kind: "no_tools" };

export type AssistantEvent = { run_id: string } & AssistantEventKind;

export interface AssistantCitation {
  source: { chat_id: number; msg_id: number };
  verified: boolean;
}

export interface AssistantAnswer {
  conversation_id: string;
  turn_seq: number | null;
  text: string;
  citations: AssistantCitation[];
  steps: AssistantToolStep[];
  input_tokens: number;
  output_tokens: number;
  period_required: boolean;
  cancelled: boolean;
  stopped: string | null;
  tools_unsupported: boolean;
}

export interface AssistantFinished {
  run_id: string;
  ok: boolean;
  cancelled: boolean;
  error: string | null;
  error_code: string | null;
  answer: AssistantAnswer | null;
}

export interface AssistantConversationInfo {
  id: string;
  title: string;
  profile_id: string;
  model: string;
  created_at: number;
  updated_at: number;
}

export interface AssistantCitationView {
  chat_id: number;
  msg_id: number;
  verified: boolean;
}

export interface AssistantTurn {
  seq: number;
  role: "user" | "assistant";
  text: string;
  cancelled: boolean;
  steps: AssistantToolStep[];
  citations: AssistantCitationView[];
  input_tokens: number | null;
  output_tokens: number | null;
  period_required: boolean;
}

export interface AssistantConversation {
  id: string;
  title: string;
  profile_id: string;
  model: string;
  turns: AssistantTurn[];
}

export type AssistantBlock =
  | { type: "text"; text: string }
  | { type: "tool_call"; id: string; name: string; arguments: unknown }
  | { type: "tool_result"; call_id: string; content: string; is_error: boolean };

/** One request body that went to a provider, without the key. */
export interface AssistantSentEntry {
  n: number;
  user_turn: number;
  created_at: number;
  request: {
    model: string;
    system: string;
    messages: Array<{ role: "user" | "assistant"; blocks: AssistantBlock[] }>;
    tools: Array<{ name: string; description: string }>;
    max_output_tokens: number;
    temperature: number | null;
  };
}

/** A pseudonym of a conversation with the sender's name the archive keeps; this screen only. */
export interface AssistantPseudonym {
  alias: string;
  name: string;
}
