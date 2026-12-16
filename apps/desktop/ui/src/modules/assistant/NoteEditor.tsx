// The editor of one note: title, Markdown text, tags, validity and the cited messages. It
// saves only when the person presses Save; a draft from the assistant arrives here unsaved.
import { useRef, useState } from "react";

import type { KnowledgeNoteInput } from "@/api/types";
import { useT } from "@/i18n/useT";
import { dayOf, endOfDay, startOfDay } from "@/lib/knowledge/dates";
import { closeEditor, saveDraft, useKnowledge } from "@/store/knowledge";
import { Dialog } from "@/ui/Dialog";
import { Field } from "@/ui/layout";

/** Tags are written separated by commas. */
const TAG_SEPARATOR = ",";

export function NoteEditor({ draft }: { draft: KnowledgeNoteInput }) {
  const t = useT();
  const busy = useKnowledge((state) => state.busy);
  const first = useRef<HTMLInputElement | null>(null);
  const [title, setTitle] = useState(draft.title);
  const [body, setBody] = useState(draft.body);
  const [tags, setTags] = useState(draft.tags.join(`${TAG_SEPARATOR} `));
  const [from, setFrom] = useState(dayOf(draft.valid_from));
  const [to, setTo] = useState(dayOf(draft.valid_to));
  const ready = title.trim().length > 0 && body.trim().length > 0;

  const save = () =>
    void saveDraft({
      ...draft,
      title: title.trim(),
      body: body.trim(),
      tags: tags
        .split(TAG_SEPARATOR)
        .map((tag) => tag.trim())
        .filter(Boolean),
      valid_from: startOfDay(from),
      valid_to: endOfDay(to),
    });

  return (
    <Dialog
      title={draft.id ? t("knowledge.editor.editTitle") : t("knowledge.editor.newTitle")}
      initialFocus={first}
      onClose={closeEditor}
      footer={
        <>
          <button type="button" className="btn" onClick={closeEditor}>
            {t("knowledge.editor.cancel")}
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !ready}
            onClick={save}
          >
            {t("knowledge.editor.save")}
          </button>
        </>
      }
    >
      <div className="flex flex-col gap-3" data-testid="knowledge-note-editor">
        {draft.from_assistant && (
          <p className="text-[length:var(--text-xs)] text-fg-3">
            {t("knowledge.editor.fromAnswer")}
          </p>
        )}
        <Field htmlFor="knowledge-note-title" label={t("knowledge.editor.title")}>
          <input
            id="knowledge-note-title"
            ref={first}
            className="input"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
          />
        </Field>
        <Field htmlFor="knowledge-note-body" label={t("knowledge.editor.body")}>
          <textarea
            id="knowledge-note-body"
            className="input min-h-[10rem]"
            value={body}
            onChange={(event) => setBody(event.target.value)}
          />
        </Field>
        <Field
          htmlFor="knowledge-note-tags"
          label={t("knowledge.editor.tags")}
          hint={t("knowledge.editor.tags.hint")}
        >
          <input
            id="knowledge-note-tags"
            className="input"
            value={tags}
            onChange={(event) => setTags(event.target.value)}
          />
        </Field>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field htmlFor="knowledge-note-from" label={t("knowledge.editor.validFrom")}>
            <input
              id="knowledge-note-from"
              type="date"
              className="input num"
              value={from}
              onChange={(event) => setFrom(event.target.value)}
            />
          </Field>
          <Field htmlFor="knowledge-note-to" label={t("knowledge.editor.validTo")}>
            <input
              id="knowledge-note-to"
              type="date"
              className="input num"
              value={to}
              onChange={(event) => setTo(event.target.value)}
            />
          </Field>
        </div>
        {draft.sources.length > 0 && (
          <p className="num text-[length:var(--text-xs)] text-fg-3">
            {t("knowledge.editor.sources", { count: draft.sources.length })}
          </p>
        )}
      </div>
    </Dialog>
  );
}

/** The editor, when one is open. */
export function OpenNoteEditor() {
  const draft = useKnowledge((state) => state.draft);
  return draft === null ? null : <NoteEditor key={draft.id ?? "new"} draft={draft} />;
}
