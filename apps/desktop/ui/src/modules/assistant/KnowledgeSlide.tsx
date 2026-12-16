// The knowledge the person keeps: notes (with their validity and sources), saved queries,
// the topics of the index, and which packs the assistant and the search see.
import { Pencil, Plus, Search, Trash2 } from "lucide-react";
import { useEffect } from "react";

import { RichText } from "@/ui/RichText";
import { useLanguage, useT } from "@/i18n/useT";
import { formatCount } from "@/lib/format";
import { formatMoment } from "@/lib/telegram/format";
import { useSlideActive } from "@/modules/slideContext";
import {
  deleteNote,
  deleteQuery,
  editNote,
  loadKnowledge,
  loadNotes,
  loadPacks,
  mountPack,
  openSearch,
  useKnowledge,
} from "@/store/knowledge";
import { Switch } from "@/ui/controls";
import { Badge, Panel } from "@/ui/layout";

import { OpenNoteEditor } from "./NoteEditor";

function NotesPanel() {
  const t = useT();
  const language = useLanguage();
  const notes = useKnowledge((state) => state.notes);
  const query = useKnowledge((state) => state.noteQuery);
  const busy = useKnowledge((state) => state.busy);
  return (
    <Panel
      title={t("knowledge.notes.title")}
      help="knowledge.notes"
      actions={
        <button type="button" className="btn btn-sm" onClick={() => editNote(null)}>
          <Plus className="size-3.5" aria-hidden />
          {t("knowledge.notes.new")}
        </button>
      }
    >
      <div className="flex flex-col gap-3" data-testid="knowledge-notes">
        <form
          className="flex gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            void loadNotes();
          }}
        >
          <input
            type="search"
            className="input flex-1"
            aria-label={t("knowledge.notes.search")}
            placeholder={t("knowledge.notes.search")}
            value={query}
            onChange={(event) => useKnowledge.setState({ noteQuery: event.target.value })}
          />
          <button type="submit" className="btn btn-sm" disabled={busy}>
            <Search className="size-3.5" aria-hidden />
            {t("knowledge.notes.find")}
          </button>
        </form>
        {notes.length === 0 ? (
          <p className="text-[length:var(--text-sm)] text-fg-3">{t("knowledge.notes.none")}</p>
        ) : (
          <ul className="flex flex-col">
            {notes.map((note) => (
              <li
                key={note.id}
                data-testid="knowledge-note"
                className="flex flex-col gap-1 border-t border-line py-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate font-medium">{note.title}</span>
                    {note.outdated && <Badge tone="warning">{t("knowledge.notes.outdated")}</Badge>}
                    {note.origin === "assistant" && (
                      <Badge tone="accent">{t("knowledge.notes.fromAssistant")}</Badge>
                    )}
                  </div>
                  <div className="flex shrink-0 gap-1">
                    <button
                      type="button"
                      className="btn btn-sm"
                      aria-label={t("knowledge.notes.edit")}
                      onClick={() => editNote(note)}
                    >
                      <Pencil className="size-3.5" aria-hidden />
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      aria-label={t("knowledge.notes.delete")}
                      disabled={busy}
                      onClick={() => void deleteNote(note.id)}
                    >
                      <Trash2 className="size-3.5" aria-hidden />
                    </button>
                  </div>
                </div>
                <div className="text-[length:var(--text-sm)] text-fg-2">
                  <RichText text={note.body} />
                </div>
                <p className="num text-[length:var(--text-xs)] text-fg-3">
                  {formatMoment(note.updated_at, language)}
                  {note.tags.length > 0 && ` · ${note.tags.join(", ")}`}
                  {note.sources.length > 0 &&
                    ` · ${t("knowledge.notes.sources", { count: note.sources.length })}`}
                </p>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Panel>
  );
}

function QueriesPanel() {
  const t = useT();
  const queries = useKnowledge((state) => state.queries);
  return (
    <Panel title={t("knowledge.queries.title")}>
      {queries.length === 0 ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("knowledge.queries.none")}</p>
      ) : (
        <ul className="flex flex-col" data-testid="knowledge-queries">
          {queries.map((saved) => (
            <li
              key={saved.id}
              className="flex items-center justify-between gap-2 border-t border-line py-1.5"
            >
              <div className="min-w-0">
                <div className="truncate text-[length:var(--text-sm)] font-medium">
                  {saved.title}
                </div>
                <div className="num truncate text-[length:var(--text-xs)] text-fg-3">
                  {saved.query}
                </div>
              </div>
              <div className="flex shrink-0 gap-1">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => openSearch(saved.query)}
                >
                  {t("knowledge.queries.open")}
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  aria-label={t("knowledge.queries.delete")}
                  onClick={() => void deleteQuery(saved.id)}
                >
                  <Trash2 className="size-3.5" aria-hidden />
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}

function TopicsPanel() {
  const t = useT();
  const language = useLanguage();
  const topics = useKnowledge((state) => state.topics);
  return (
    <Panel title={t("knowledge.topics.title")} help="knowledge.topics">
      {topics.length === 0 ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("knowledge.topics.none")}</p>
      ) : (
        <ul className="flex flex-col" data-testid="knowledge-topics">
          {topics.map((topic) => (
            <li
              key={topic.id}
              className="flex items-center justify-between gap-2 border-t border-line py-1.5 text-[length:var(--text-sm)]"
            >
              <span className="font-medium">{topic.title}</span>
              <span className="flex items-center gap-2">
                <span className="num text-fg-3">{formatCount(topic.messages, language)}</span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => openSearch(`topic:${topic.id}`)}
                >
                  {t("knowledge.topics.open")}
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}

function SeenPacksPanel() {
  const t = useT();
  const packs = useKnowledge((state) => state.packs);
  const busy = useKnowledge((state) => state.busy);
  return (
    <Panel title={t("knowledge.seen.title")} subtitle={t("knowledge.seen.text")}>
      {packs.length === 0 ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("knowledge.seen.none")}</p>
      ) : (
        <div className="flex flex-col gap-2" data-testid="knowledge-seen-packs">
          {packs.map((pack) => (
            <Switch
              key={pack.id}
              label={pack.title}
              checked={pack.mounted}
              disabled={busy}
              onChange={(mounted) => void mountPack(pack.id, mounted)}
            />
          ))}
        </div>
      )}
    </Panel>
  );
}

export function KnowledgeSlide() {
  const active = useSlideActive();
  useEffect(() => {
    if (!active) return;
    void loadKnowledge();
    void loadPacks();
  }, [active]);
  return (
    <div className="flex flex-col gap-4" data-testid="assistant-knowledge">
      <NotesPanel />
      <QueriesPanel />
      <TopicsPanel />
      <SeenPacksPanel />
      {active && <OpenNoteEditor />}
    </div>
  );
}
