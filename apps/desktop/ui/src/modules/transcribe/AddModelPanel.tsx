import { Plus } from "lucide-react";
import { useId, useState } from "react";

import { addLocalTranscribeModel } from "@/api/client";
import { useT } from "@/i18n/useT";
import {
  draftToEntry,
  emptyModelDraft,
  type ModelDraft,
  type ModelDraftField,
  validateModelDraft,
} from "@/lib/transcribe/modelEntry";
import { pushToast, reportError } from "@/store/toasts";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import { applyStatus, useTranscribeSetup } from "@/store/transcribe/setup";
import { Field, Panel } from "@/ui/layout";

import { Check } from "./fields";

interface TextFieldProps {
  field: keyof Omit<ModelDraft, "hotwords">;
  label: string;
  draft: ModelDraft;
  invalid: ReadonlyArray<ModelDraftField>;
  placeholder?: string;
  hint?: string;
  onChange(field: keyof ModelDraft, value: string): void;
}

function TextField({ field, label, draft, invalid, placeholder, hint, onChange }: TextFieldProps) {
  const id = useId();
  const bad = invalid.includes(field as ModelDraftField);
  return (
    <Field label={label} htmlFor={id} hint={hint}>
      <input
        id={id}
        className="input"
        value={draft[field]}
        placeholder={placeholder}
        aria-invalid={bad || undefined}
        data-invalid={bad || undefined}
        onChange={(event) => onChange(field, event.target.value)}
      />
    </Field>
  );
}

export function AddModelPanel() {
  const t = useT();
  const toolsDir = useTranscribeSetup((state) => state.settings.tools_dir);
  const busy = useTranscribeBusy();
  const [draft, setDraft] = useState<ModelDraft>(emptyModelDraft);
  const [submitted, setSubmitted] = useState(false);
  const [adding, setAdding] = useState(false);
  const invalid = validateModelDraft(draft);
  const shown = submitted ? invalid : [];

  const change = (field: keyof ModelDraft, value: string | boolean) => {
    setDraft((current) => ({ ...current, [field]: value }));
  };
  const text = (field: keyof Omit<ModelDraft, "hotwords">) => ({
    field,
    draft,
    invalid: shown,
    onChange: change,
  });

  const submit = async () => {
    setSubmitted(true);
    if (invalid.length > 0) return;
    setAdding(true);
    try {
      applyStatus(await addLocalTranscribeModel(draftToEntry(draft), toolsDir));
      pushToast("success", "transcribe.add.done");
      setDraft(emptyModelDraft());
      setSubmitted(false);
    } catch (error) {
      reportError("transcribe.add.failed", error);
    } finally {
      setAdding(false);
    }
  };

  return (
    <Panel title={t("transcribe.add.title")} help="transcribe.add">
      <p className="text-[length:var(--text-sm)] text-fg-3">{t("transcribe.add.intro")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          {...text("id")}
          label={t("transcribe.add.id")}
          hint={t("transcribe.add.id.hint")}
        />
        <TextField {...text("title")} label={t("transcribe.add.titleField")} />
        <TextField {...text("backend")} label={t("transcribe.add.backend")} />
        <TextField {...text("engineBackend")} label={t("transcribe.add.engineBackend")} />
        <TextField {...text("repo")} label={t("transcribe.add.repo")} placeholder="owner/name" />
        <TextField {...text("file")} label={t("transcribe.add.file")} placeholder="model.gguf" />
        <TextField {...text("revision")} label={t("transcribe.add.revision")} />
        <TextField
          {...text("sha256")}
          label={t("transcribe.add.sha256")}
          hint={t("transcribe.add.sha256.hint")}
        />
        <TextField
          {...text("languages")}
          label={t("transcribe.add.languages")}
          placeholder="ru, en"
          hint={t("transcribe.add.languages.hint")}
        />
        <TextField {...text("approxRamMb")} label={t("transcribe.add.ram")} />
        <TextField {...text("license")} label={t("transcribe.add.license")} />
        <TextField {...text("minEngine")} label={t("transcribe.add.minEngine")} />
        <div className="sm:col-span-2">
          <TextField {...text("notes")} label={t("transcribe.add.notes")} />
        </div>
      </div>
      <Check
        label={t("transcribe.add.hotwords")}
        checked={draft.hotwords}
        onChange={(checked) => change("hotwords", checked)}
      />
      {shown.length > 0 && (
        <ul
          className="list-disc pl-5 text-[length:var(--text-sm)] text-danger"
          role="alert"
          data-testid="transcribe-add-errors"
        >
          {shown.map((field) => (
            <li key={field}>{t(`transcribe.add.error.${field}`)}</li>
          ))}
        </ul>
      )}
      <div>
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy || adding}
          onClick={() => void submit()}
        >
          <Plus className="size-3.5" aria-hidden />
          {t("transcribe.add.submit")}
        </button>
      </div>
    </Panel>
  );
}
