import { useId, useState } from "react";

import type { TranscribeSpeakerMode, TranscribeSpeechDetection } from "@/api/types";
import { useT } from "@/i18n/useT";
import { isLanguageCode, languageCodes } from "@/lib/transcribe/languages";
import { modelChoices, modelTitleFor } from "@/lib/transcribe/options";
import {
  chooseHotwordsFile,
  clearHotwordsFile,
  patchSettings,
  setLanguage,
  setModel,
  setTrack,
  useTranscribeSetup,
} from "@/store/transcribe/setup";
import { PathField, Segmented, Switch } from "@/ui/controls";
import { Field, Panel } from "@/ui/layout";

import { LanguageSelect, NumberField } from "./fields";

const MAX_SPEAKERS = 20;

function speakerCount(mode: TranscribeSpeakerMode): number {
  return mode.mode === "auto" ? mode.max : mode.mode === "exact" ? mode.count : 2;
}

export function RecognitionPanel() {
  const t = useT();
  const modelId = useId();
  const otherId = useId();
  const settings = useTranscribeSetup((state) => state.settings);
  const status = useTranscribeSetup((state) => state.status);
  const model = useTranscribeSetup((state) => state.model);
  const track = useTranscribeSetup((state) => state.track);
  const hotwords = useTranscribeSetup((state) => state.hotwordsFile);
  const [other, setOther] = useState(() => settings.language);
  const codes = languageCodes(status);
  const choices = modelChoices(status, settings.language);
  const effective = modelTitleFor(status, status?.effective_models[settings.language] ?? null);
  const speakers = settings.speakers;

  const setSpeakers = (mode: TranscribeSpeakerMode["mode"], count = speakerCount(speakers)) => {
    if (mode === "off") patchSettings({ speakers: { mode: "off" } });
    else if (mode === "exact") patchSettings({ speakers: { mode: "exact", count } });
    else patchSettings({ speakers: { mode: "auto", max: count } });
  };

  return (
    <Panel title={t("transcribe.recognition.title")}>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={t("transcribe.language")} help="transcribe.language">
          <LanguageSelect
            codes={codes}
            value={settings.language}
            label={t("transcribe.language")}
            onChange={setLanguage}
          />
        </Field>
        <Field label={t("transcribe.language.other")} htmlFor={otherId}>
          <input
            id={otherId}
            className="input num"
            maxLength={2}
            placeholder="xx"
            value={codes.includes(other) ? "" : other}
            onChange={(event) => {
              const code = event.target.value.trim().toLowerCase();
              setOther(code);
              if (isLanguageCode(code)) setLanguage(code);
            }}
          />
        </Field>
        <Field
          label={t("transcribe.model")}
          htmlFor={modelId}
          help="transcribe.model"
          className="sm:col-span-2"
        >
          <select
            id={modelId}
            className="select"
            value={model ?? ""}
            onChange={(event) => setModel(event.target.value || null)}
          >
            <option value="">
              {effective
                ? t("transcribe.model.autoNamed", { title: effective })
                : t("transcribe.model.auto")}
            </option>
            {choices.map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.title}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <Field label={t("transcribe.speakers")} help="transcribe.speakers">
        <div className="flex flex-wrap items-end gap-3">
          <Segmented
            label={t("transcribe.speakers")}
            value={speakers.mode}
            onChange={(mode) => setSpeakers(mode)}
            options={[
              { value: "auto", label: t("transcribe.speakers.auto") },
              { value: "exact", label: t("transcribe.speakers.exact") },
              { value: "off", label: t("transcribe.speakers.off") },
            ]}
          />
          {speakers.mode !== "off" && (
            <NumberField
              className="w-28"
              label={
                speakers.mode === "auto"
                  ? t("transcribe.speakers.max")
                  : t("transcribe.speakers.count")
              }
              value={speakerCount(speakers)}
              min={speakers.mode === "exact" ? 1 : 2}
              max={MAX_SPEAKERS}
              onChange={(count) => setSpeakers(speakers.mode, Math.round(count))}
            />
          )}
        </div>
      </Field>
      <Field label={t("transcribe.speech")} help="transcribe.speech">
        <Segmented<TranscribeSpeechDetection>
          label={t("transcribe.speech")}
          value={settings.speech_detection}
          onChange={(speech_detection) => patchSettings({ speech_detection })}
          showHint
          options={[
            {
              value: "sensitive",
              label: t("transcribe.speech.sensitive"),
              hint: t("transcribe.speech.sensitive.hint"),
            },
            {
              value: "standard",
              label: t("transcribe.speech.standard"),
              hint: t("transcribe.speech.standard.hint"),
            },
            {
              value: "strict",
              label: t("transcribe.speech.strict"),
              hint: t("transcribe.speech.strict.hint"),
            },
            {
              value: "off",
              label: t("transcribe.speech.off"),
              hint: t("transcribe.speech.off.hint"),
            },
          ]}
        />
      </Field>
      <Switch
        label={t("transcribe.cleanAudio")}
        hint={t("transcribe.cleanAudio.hint")}
        help="transcribe.cleanAudio"
        checked={settings.clean_audio}
        onChange={(clean_audio) => patchSettings({ clean_audio })}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <NumberField
          label={t("transcribe.track")}
          value={track + 1}
          min={1}
          max={32}
          onChange={(value) => setTrack(Math.max(0, Math.round(value) - 1))}
          hint={t("transcribe.track.hint")}
        />
        <Field label={t("transcribe.device")} help="transcribe.device">
          <Segmented
            label={t("transcribe.device")}
            value={settings.device}
            onChange={(device) => patchSettings({ device })}
            options={[
              { value: "auto", label: t("transcribe.device.auto") },
              { value: "cpu", label: t("transcribe.device.cpu") },
            ]}
          />
        </Field>
      </div>
      <PathField
        label={t("transcribe.hotwords")}
        help="transcribe.hotwords"
        path={hotwords}
        placeholder={t("transcribe.hotwords.none")}
        changeLabel={t("common.change")}
        onChange={() => void chooseHotwordsFile()}
        resetLabel={hotwords === null ? undefined : t("transcribe.hotwords.clear")}
        onReset={clearHotwordsFile}
        note={t("transcribe.hotwords.note")}
      />
    </Panel>
  );
}
