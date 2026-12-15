import { Cloud, Home, KeyRound, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";

import type { AssistantProfileView, AssistantSettings, ProviderProfile } from "@/api/types";
import { useT } from "@/i18n/useT";
import { useSlideActive } from "@/modules/slideContext";
import { refreshStatus, useAssistantChat } from "@/store/assistant/chat";
import {
  activateProfile,
  addProfile,
  allowSending,
  changeDraft,
  clearKey,
  clearSentLog,
  deleteProfile,
  editProfile,
  loadModelList,
  loadModelsSlide,
  saveDraft,
  saveSettings,
  storeKey,
  useAssistantModels,
} from "@/store/assistant/models";
import { Badge, Callout, Field, Panel } from "@/ui/layout";
import { Switch } from "@/ui/controls";

function numberOf(text: string, fallback: number): number {
  const parsed = Number(text);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function Where({ profile }: { profile: AssistantProfileView }) {
  const t = useT();
  if (profile.kind === "demo")
    return <Badge tone="success">{t("assistant.models.where.demo")}</Badge>;
  if (!profile.cloud) {
    return (
      <Badge tone="success">
        <Home className="mr-1 inline size-3" aria-hidden />
        {t("assistant.models.where.local")}
      </Badge>
    );
  }
  return (
    <Badge tone="warning">
      <Cloud className="mr-1 inline size-3" aria-hidden />
      {t("assistant.models.where.cloud", { host: profile.host ?? "?" })}
    </Badge>
  );
}

function ProfileEditor({
  draft,
  view,
}: {
  draft: ProviderProfile;
  view: AssistantProfileView | undefined;
}) {
  const t = useT();
  const models = useAssistantModels((state) => state.models[draft.id]);
  const busy = useAssistantModels((state) => state.busy);
  const [key, setKey] = useState("");
  const demo = draft.kind === "demo";
  const list = `models-${draft.id}`;

  return (
    <Panel title={draft.display_name || draft.id} actions={<Badge>{draft.id}</Badge>}>
      <div className="grid grid-cols-2 gap-3" data-testid="assistant-profile-editor">
        <Field label={t("assistant.models.field.name")} htmlFor="profile-name">
          <input
            id="profile-name"
            className="input"
            value={draft.display_name}
            disabled={demo}
            onChange={(event) => changeDraft({ display_name: event.target.value })}
          />
        </Field>
        <Field label={t("assistant.models.field.kind")} htmlFor="profile-kind">
          <select
            id="profile-kind"
            className="input"
            value={draft.kind}
            disabled={demo}
            onChange={(event) =>
              changeDraft({ kind: event.target.value as ProviderProfile["kind"] })
            }
          >
            <option value="openai_compatible">
              {t("assistant.models.kind.openai_compatible")}
            </option>
            <option value="anthropic">{t("assistant.models.kind.anthropic")}</option>
            {demo && <option value="demo">{t("assistant.models.kind.demo")}</option>}
          </select>
        </Field>
        {!demo && (
          <>
            <Field
              label={t("assistant.models.field.address")}
              hint={t("assistant.models.field.address.hint")}
              htmlFor="profile-address"
              className="col-span-2"
            >
              <input
                id="profile-address"
                className="input"
                value={draft.base_url}
                onChange={(event) => changeDraft({ base_url: event.target.value })}
              />
            </Field>
            <Field
              label={t("assistant.models.field.model")}
              hint={t("assistant.models.field.model.hint")}
              htmlFor="profile-model"
            >
              <input
                id="profile-model"
                className="input"
                list={list}
                value={draft.model}
                onChange={(event) => changeDraft({ model: event.target.value })}
              />
              <datalist id={list}>
                {(models ?? []).map((model) => (
                  <option key={model} value={model} />
                ))}
              </datalist>
            </Field>
            <div className="flex items-end">
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => void loadModelList(draft.id)}
              >
                {t("assistant.models.loadModels")}
              </button>
            </div>
            <Field label={t("assistant.models.field.tools")} htmlFor="profile-tools">
              <select
                id="profile-tools"
                className="input"
                value={draft.supports_tools}
                onChange={(event) =>
                  changeDraft({
                    supports_tools: event.target.value as ProviderProfile["supports_tools"],
                  })
                }
              >
                <option value="auto">{t("assistant.models.tools.auto")}</option>
                <option value="yes">{t("assistant.models.tools.yes")}</option>
                <option value="no">{t("assistant.models.tools.no")}</option>
              </select>
            </Field>
            <div />
            <Field label={t("assistant.models.field.context")} htmlFor="profile-context">
              <input
                id="profile-context"
                className="input"
                type="number"
                min={1000}
                value={draft.context_tokens}
                onChange={(event) =>
                  changeDraft({
                    context_tokens: numberOf(event.target.value, draft.context_tokens),
                  })
                }
              />
            </Field>
            <Field label={t("assistant.models.field.output")} htmlFor="profile-output">
              <input
                id="profile-output"
                className="input"
                type="number"
                min={100}
                value={draft.max_output_tokens}
                onChange={(event) =>
                  changeDraft({
                    max_output_tokens: numberOf(event.target.value, draft.max_output_tokens),
                  })
                }
              />
            </Field>
          </>
        )}
      </div>

      <div className="mt-3 flex flex-col gap-2" data-testid="assistant-key">
        <p className="flex items-center gap-1.5 text-[length:var(--text-sm)] font-medium">
          <KeyRound className="size-3.5" aria-hidden />
          {t("assistant.models.key")}
        </p>
        {!draft.key_required && (
          <p className="text-[length:var(--text-sm)] text-fg-3">
            {t("assistant.models.key.notNeeded")}
          </p>
        )}
        {draft.key_required && (
          <>
            <p className="text-[length:var(--text-sm)]">
              {view?.key_stored ? t("assistant.models.key.stored") : t("assistant.models.key.none")}
            </p>
            <div className="flex flex-wrap gap-2">
              <input
                type="password"
                autoComplete="off"
                className="input w-72"
                value={key}
                placeholder={t("assistant.models.key.placeholder")}
                aria-label={t("assistant.models.key")}
                onChange={(event) => setKey(event.target.value)}
              />
              <button
                type="button"
                className="btn"
                disabled={busy || key.trim() === "" || view === undefined}
                onClick={() => {
                  const typed = key;
                  setKey("");
                  void storeKey(draft.id, typed);
                }}
              >
                {t("assistant.models.key.set")}
              </button>
              {view?.key_stored && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={() => void clearKey(draft.id)}
                >
                  {t("assistant.models.key.clear")}
                </button>
              )}
            </div>
            <p className="text-[length:var(--text-xs)] text-fg-3">
              {t("assistant.models.key.hint")}
            </p>
          </>
        )}
      </div>

      <div className="mt-3 flex flex-wrap gap-2">
        {!demo && (
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy}
            onClick={() => void saveDraft()}
          >
            {t("assistant.models.save")}
          </button>
        )}
        {view && (
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => void activateProfile(draft.id)}
          >
            {t("assistant.models.use")}
          </button>
        )}
      </div>
    </Panel>
  );
}

function Settings({ settings }: { settings: AssistantSettings }) {
  const t = useT();
  const busy = useAssistantModels((state) => state.busy);
  const [draft, setDraft] = useState(settings);
  const [seen, setSeen] = useState(settings);
  if (seen !== settings) {
    setSeen(settings);
    setDraft(settings);
  }
  const set = (change: (copy: AssistantSettings) => void) =>
    setDraft((current) => {
      const copy = structuredClone(current);
      change(copy);
      return copy;
    });
  return (
    <div className="flex flex-col gap-3" data-testid="assistant-settings">
      <Panel title={t("assistant.models.privacy")}>
        <div className="flex flex-col gap-3">
          <Callout tone="success">
            <strong>{t("assistant.models.privacy.names")}</strong>{" "}
            {t("assistant.models.privacy.names.text")}
          </Callout>
          <Switch
            label={t("assistant.models.privacy.mask")}
            checked={draft.privacy.mask_phones_and_emails}
            onChange={(on) => set((copy) => void (copy.privacy.mask_phones_and_emails = on))}
          />
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("assistant.models.privacy.snippet")} htmlFor="privacy-snippet">
              <input
                id="privacy-snippet"
                className="input"
                type="number"
                value={draft.privacy.max_snippet_chars}
                onChange={(event) =>
                  set(
                    (copy) =>
                      void (copy.privacy.max_snippet_chars = numberOf(event.target.value, 600)),
                  )
                }
              />
            </Field>
            <Field label={t("assistant.models.privacy.results")} htmlFor="privacy-results">
              <input
                id="privacy-results"
                className="input"
                type="number"
                value={draft.privacy.max_results_per_call}
                onChange={(event) =>
                  set(
                    (copy) =>
                      void (copy.privacy.max_results_per_call = numberOf(event.target.value, 20)),
                  )
                }
              />
            </Field>
          </div>
        </div>
      </Panel>

      <Panel title={t("assistant.models.period")}>
        <div className="grid grid-cols-3 gap-3">
          <Field label={t("assistant.models.period.policy")} htmlFor="period-policy">
            <select
              id="period-policy"
              className="input"
              value={draft.period.policy}
              onChange={(event) =>
                set((copy) => void (copy.period.policy = event.target.value as "ask" | "default"))
              }
            >
              <option value="ask">{t("assistant.models.period.ask")}</option>
              <option value="default">{t("assistant.models.period.default")}</option>
            </select>
          </Field>
          <Field label={t("assistant.models.period.default.value")} htmlFor="period-default">
            <input
              id="period-default"
              className="input"
              value={draft.period.default}
              onChange={(event) => set((copy) => void (copy.period.default = event.target.value))}
            />
          </Field>
          <Field label={t("assistant.models.period.zone")} htmlFor="period-zone">
            <input
              id="period-zone"
              className="input"
              value={draft.period.time_zone}
              onChange={(event) => set((copy) => void (copy.period.time_zone = event.target.value))}
            />
          </Field>
        </div>
      </Panel>

      <Panel title={t("assistant.models.limits")}>
        <div className="grid grid-cols-3 gap-3">
          {(
            [
              ["max_rounds", "assistant.models.limits.rounds"],
              ["max_calls_per_round", "assistant.models.limits.calls"],
              ["tool_output_tokens", "assistant.models.limits.output"],
              ["answer_timeout_seconds", "assistant.models.limits.timeout"],
            ] as const
          ).map(([field, label]) => (
            <Field key={field} label={t(label)} htmlFor={`limit-${field}`}>
              <input
                id={`limit-${field}`}
                className="input"
                type="number"
                value={draft.limits[field]}
                onChange={(event) =>
                  set(
                    (copy) =>
                      void (copy.limits[field] = numberOf(event.target.value, copy.limits[field])),
                  )
                }
              />
            </Field>
          ))}
          <Field label={t("assistant.models.limits.share")} htmlFor="limit-share">
            <input
              id="limit-share"
              className="input"
              type="number"
              min={10}
              max={95}
              value={Math.round(draft.limits.context_share * 100)}
              onChange={(event) =>
                set(
                  (copy) =>
                    void (copy.limits.context_share = numberOf(event.target.value, 60) / 100),
                )
              }
            />
          </Field>
        </div>
      </Panel>

      <Panel title={t("assistant.models.sent")} help="assistant.sent">
        <div className="flex flex-col gap-3">
          <Switch
            label={t("assistant.models.sent.enabled")}
            checked={draft.sent_log.enabled}
            onChange={(on) => set((copy) => void (copy.sent_log.enabled = on))}
          />
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("assistant.models.sent.days")} htmlFor="sent-days">
              <input
                id="sent-days"
                className="input"
                type="number"
                value={draft.sent_log.retention_days}
                onChange={(event) =>
                  set(
                    (copy) =>
                      void (copy.sent_log.retention_days = numberOf(event.target.value, 30)),
                  )
                }
              />
            </Field>
            <Field label={t("assistant.models.sent.megabytes")} htmlFor="sent-mb">
              <input
                id="sent-mb"
                className="input"
                type="number"
                value={draft.sent_log.max_megabytes}
                onChange={(event) =>
                  set(
                    (copy) =>
                      void (copy.sent_log.max_megabytes = numberOf(event.target.value, 200)),
                  )
                }
              />
            </Field>
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void clearSentLog()}
            >
              {t("assistant.models.sent.clear")}
            </button>
          </div>
        </div>
      </Panel>

      <div>
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy}
          onClick={() => void saveSettings(draft)}
        >
          {t("assistant.models.saveSettings")}
        </button>
      </div>
    </div>
  );
}

export function ModelsSlide() {
  const t = useT();
  const active = useSlideActive();
  const { settings, presets, draft } = useAssistantModels();
  const status = useAssistantChat((state) => state.status);

  useEffect(() => {
    if (!active) return;
    void loadModelsSlide();
    void refreshStatus();
  }, [active]);

  if (!settings) {
    return (
      <p className="text-[length:var(--text-sm)] text-fg-3" data-testid="assistant-models">
        {t("assistant.loading")}
      </p>
    );
  }
  const view = (id: string) => status?.profiles.find((profile) => profile.id === id);
  const draftView = draft ? view(draft.id) : undefined;

  return (
    <div className="flex flex-col gap-3" data-testid="assistant-models">
      <Panel title={t("assistant.models.switch")} help="slide.assistant.models">
        <Switch
          label={t("assistant.models.switch")}
          hint={t("assistant.models.switch.hint")}
          checked={status?.enabled ?? false}
          onChange={(on) => void allowSending(on)}
        />
      </Panel>

      <Panel
        title={t("assistant.models.profiles")}
        actions={
          <>
            <select
              className="input h-8 w-auto"
              aria-label={t("assistant.models.addFrom")}
              value=""
              onChange={(event) => {
                const chosen = event.target.value;
                if (chosen === "") return;
                addProfile(
                  chosen === "blank"
                    ? null
                    : (presets.find((preset) => preset.id === chosen) ?? null),
                );
              }}
            >
              <option value="">{t("assistant.models.add")}</option>
              <option value="blank">{t("assistant.models.addBlank")}</option>
              {presets
                .filter((preset) => preset.kind !== "demo")
                .map((preset) => (
                  <option key={preset.id} value={preset.id}>
                    {preset.display_name}
                  </option>
                ))}
            </select>
            <Plus className="size-3.5 text-fg-3" aria-hidden />
          </>
        }
      >
        <ul className="flex flex-col gap-1" data-testid="assistant-profiles">
          {settings.profiles.map((profile) => {
            const profileView = view(profile.id);
            const inUse = settings.active_profile === profile.id;
            return (
              <li
                key={profile.id}
                className="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border border-line px-2 py-1"
              >
                <button
                  type="button"
                  className="btn btn-ghost flex-1 justify-start"
                  onClick={() => editProfile(profile)}
                  aria-label={`${t("assistant.models.edit")}: ${profile.display_name}`}
                >
                  {profile.display_name}
                </button>
                {profileView && <Where profile={profileView} />}
                {inUse && <Badge tone="accent">{t("assistant.models.active")}</Badge>}
                {profile.id !== "demo" && (
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm btn-icon"
                    aria-label={`${t("assistant.models.delete")}: ${profile.display_name}`}
                    title={t("assistant.models.delete")}
                    onClick={() => {
                      if (
                        window.confirm(
                          t("assistant.models.deleteConfirm", { name: profile.display_name }),
                        )
                      ) {
                        void deleteProfile(profile.id);
                      }
                    }}
                  >
                    <Trash2 className="size-3.5" aria-hidden />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      </Panel>

      {draft && <ProfileEditor draft={draft} view={draftView} />}
      <Settings settings={settings} />
    </div>
  );
}
