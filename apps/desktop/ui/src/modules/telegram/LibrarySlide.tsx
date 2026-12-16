// The library of chats to collect: one entry per group or channel, each switched on or off
// without touching what is already on disk, with what the collector's last lookup of it found.
// Invitation hashes are shown cut short, and an entry is edited by its position in the file,
// never by the hash.
import { ListChecks, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";

import { useT } from "@/i18n/useT";
import { useSlideActive } from "@/modules/slideContext";
import {
  addLibraryEntry,
  loadTelegramLibrary,
  removeLibraryEntry,
  setLibraryEnabled,
  useTelegramCollector,
} from "@/store/telegram/collector";
import type { TelegramLookupStatus } from "@/api/types";
import { Switch } from "@/ui/controls";
import { Badge, Callout, Field, Panel, type Tone } from "@/ui/layout";

import { DialogPicker } from "./DialogPicker";

const LOOKUP_TONE: Record<TelegramLookupStatus, Tone> = {
  found: "success",
  need_to_join: "warning",
  not_found: "danger",
  ambiguous: "warning",
  not_a_chat: "danger",
  lookup_failed: "warning",
};

export function LibrarySlide() {
  const t = useT();
  const active = useSlideActive();
  const library = useTelegramCollector((state) => state.library);
  const busy = useTelegramCollector((state) => state.busy);
  const failed = useTelegramCollector((state) => state.failed);
  const lookups = useTelegramCollector((state) => state.status?.library);
  const [reference, setReference] = useState("");
  const [name, setName] = useState("");

  useEffect(() => {
    if (active) void loadTelegramLibrary();
  }, [active]);

  const add = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = reference.trim();
    if (!trimmed) return;
    void addLibraryEntry(trimmed, name.trim() || null);
    setReference("");
    setName("");
  };

  return (
    <div className="flex flex-col gap-4" data-testid="telegram-library">
      <Panel title={t("telegram.library.title")} help="slide.telegram.library">
        <div className="flex flex-col gap-3">
          <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.library.text")}</p>
          {failed !== null && library.length === 0 && (
            <Callout tone="danger">{t("telegram.library.unreadable")}</Callout>
          )}
          {library.length === 0 ? (
            <p className="text-[length:var(--text-sm)] text-fg-3">{t("telegram.library.empty")}</p>
          ) : (
            <ul className="flex flex-col">
              {library.map((entry) => (
                <li
                  key={entry.index}
                  data-testid="telegram-library-entry"
                  className="flex items-start justify-between gap-3 border-t border-line py-2"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 truncate text-[length:var(--text-sm)] font-medium">
                      {entry.name ?? entry.reference}
                      {entry.enabled &&
                        lookups
                          ?.filter((lookup) => lookup.reference === entry.reference)
                          .map((lookup) => (
                            <Badge key={lookup.status} tone={LOOKUP_TONE[lookup.status]}>
                              {t(`telegram.library.lookup.${lookup.status}`)}
                            </Badge>
                          ))}
                    </div>
                    {entry.name !== null && (
                      <div className="num truncate text-[length:var(--text-xs)] text-fg-3">
                        {entry.reference}
                      </div>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-3">
                    <Switch
                      label={t("telegram.library.collect")}
                      checked={entry.enabled}
                      disabled={busy}
                      onChange={(enabled) =>
                        void setLibraryEnabled(entry.index, enabled ? "enable" : "disable")
                      }
                    />
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busy}
                      onClick={() => void removeLibraryEntry(entry.index)}
                    >
                      <Trash2 className="size-3.5" aria-hidden />
                      {t("telegram.library.remove")}
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      </Panel>

      <DialogPicker />

      <Panel title={t("telegram.library.add")} help="slide.telegram.library">
        <form className="flex max-w-[52rem] flex-col gap-3" onSubmit={add}>
          <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.library.add.text")}</p>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field htmlFor="telegram-library-reference" label={t("telegram.library.reference")}>
              <input
                id="telegram-library-reference"
                className="input num"
                placeholder={t("telegram.library.reference.placeholder")}
                value={reference}
                onChange={(event) => setReference(event.target.value)}
                disabled={busy}
              />
            </Field>
            <Field htmlFor="telegram-library-name" label={t("telegram.library.name")}>
              <input
                id="telegram-library-name"
                className="input"
                placeholder={t("telegram.library.name.placeholder")}
                value={name}
                onChange={(event) => setName(event.target.value)}
                disabled={busy}
              />
            </Field>
          </div>
          <div>
            <button
              type="submit"
              className="btn btn-primary"
              disabled={busy || reference.trim().length === 0}
            >
              <Plus className="size-3.5" aria-hidden />
              {t("telegram.library.addButton")}
            </button>
          </div>
        </form>
      </Panel>

      <p className="flex items-start gap-2 text-[length:var(--text-xs)] text-fg-3">
        <ListChecks className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        {t("telegram.library.privacy")}
      </p>
    </div>
  );
}
