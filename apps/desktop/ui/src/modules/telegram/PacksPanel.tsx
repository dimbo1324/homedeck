// Knowledge packs on the Data slide: whole months kept apart from the live archive. Creating
// one only reads the archive; moving months out deletes them from it and is confirmed first.
import { useState } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes, formatCount } from "@/lib/format";
import { formatMoment } from "@/lib/telegram/format";
import {
  createPack,
  exportPack,
  importPack,
  loadPacks,
  mergeBack,
  mountPack,
  moveOut,
  useKnowledge,
  verifyPack,
} from "@/store/knowledge";
import { Badge, Callout, Field, Panel } from "@/ui/layout";

/** `YYYY-MM`, as the month inputs give it. */
const MONTH = /^\d{4}-\d{2}$/;

function PackList() {
  const t = useT();
  const language = useLanguage();
  const packs = useKnowledge((state) => state.packs);
  const busy = useKnowledge((state) => state.busy);
  const checked = useKnowledge((state) => state.checked);
  if (packs.length === 0) {
    return <p className="text-[length:var(--text-sm)] text-fg-3">{t("knowledge.packs.none")}</p>;
  }
  return (
    <ul className="flex flex-col">
      {packs.map((pack) => (
        <li
          key={pack.id}
          data-testid="knowledge-pack"
          className="flex flex-col gap-1 border-t border-line py-2"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{pack.title}</span>
            {pack.mounted && <Badge tone="success">{t("knowledge.packs.mounted")}</Badge>}
          </div>
          <p className="num text-[length:var(--text-xs)] text-fg-3">
            {formatMoment(pack.since, language)} – {formatMoment(pack.until, language)} ·{" "}
            {t("knowledge.packs.size", {
              chats: pack.chats.length,
              records: formatCount(pack.records, language),
              size: formatBytes(pack.bytes, language),
            })}
          </p>
          <div className="flex flex-wrap gap-1">
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => void mountPack(pack.id, !pack.mounted)}
            >
              {pack.mounted ? t("knowledge.packs.unmount") : t("knowledge.packs.mount")}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => void verifyPack(pack.id)}
            >
              {t("knowledge.packs.verify")}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => void exportPack(pack)}
            >
              {t("knowledge.packs.export")}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => void mergeBack(pack.id)}
            >
              {t("knowledge.packs.mergeBack")}
            </button>
          </div>
          {checked?.id === pack.id && (
            <Callout
              tone={
                checked.report.changed.length +
                  checked.report.missing.length +
                  checked.report.unlisted.length ===
                0
                  ? "success"
                  : "danger"
              }
            >
              {t("knowledge.packs.checked", {
                matched: checked.report.matched,
                changed: checked.report.changed.length,
                missing: checked.report.missing.length,
                unlisted: checked.report.unlisted.length,
              })}
            </Callout>
          )}
        </li>
      ))}
    </ul>
  );
}

function CreateForm() {
  const t = useT();
  const busy = useKnowledge((state) => state.busy);
  const [title, setTitle] = useState("");
  const [since, setSince] = useState("");
  const [until, setUntil] = useState("");
  const [before, setBefore] = useState("");
  const [confirming, setConfirming] = useState(false);
  const monthOrNull = (month: string) => (MONTH.test(month) ? month : null);

  return (
    <div className="flex flex-col gap-3" data-testid="knowledge-pack-create">
      <Field htmlFor="knowledge-pack-title" label={t("knowledge.packs.title.field")}>
        <input
          id="knowledge-pack-title"
          className="input"
          value={title}
          onChange={(event) => setTitle(event.target.value)}
        />
      </Field>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field htmlFor="knowledge-pack-since" label={t("knowledge.packs.since")}>
          <input
            id="knowledge-pack-since"
            type="month"
            className="input num"
            value={since}
            onChange={(event) => setSince(event.target.value)}
          />
        </Field>
        <Field htmlFor="knowledge-pack-until" label={t("knowledge.packs.until")}>
          <input
            id="knowledge-pack-until"
            type="month"
            className="input num"
            value={until}
            onChange={(event) => setUntil(event.target.value)}
          />
        </Field>
      </div>
      <div>
        <button
          type="button"
          className="btn btn-sm"
          disabled={busy || title.trim() === ""}
          onClick={() =>
            void createPack({
              title: title.trim(),
              chats: [],
              since_month: monthOrNull(since),
              until_month: monthOrNull(until),
            })
          }
        >
          {t("knowledge.packs.create")}
        </button>
      </div>
      <div className="flex flex-col gap-2 border-t border-line pt-3">
        <p className="text-[length:var(--text-sm)] text-fg-2">
          {t("knowledge.packs.moveOut.text")}
        </p>
        <Field htmlFor="knowledge-pack-before" label={t("knowledge.packs.before")}>
          <input
            id="knowledge-pack-before"
            type="month"
            className="input num max-w-[12rem]"
            value={before}
            onChange={(event) => {
              setBefore(event.target.value);
              setConfirming(false);
            }}
          />
        </Field>
        <div className="flex flex-wrap gap-2">
          {!confirming ? (
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy || title.trim() === "" || !MONTH.test(before)}
              onClick={() => setConfirming(true)}
            >
              {t("knowledge.packs.moveOut")}
            </button>
          ) : (
            <>
              <button
                type="button"
                className="btn btn-sm btn-danger"
                disabled={busy}
                onClick={() =>
                  void moveOut(title.trim(), [], before).then(() => setConfirming(false))
                }
              >
                {t("knowledge.packs.moveOut.confirm", { month: before })}
              </button>
              <button type="button" className="btn btn-sm" onClick={() => setConfirming(false)}>
                {t("knowledge.editor.cancel")}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

export function PacksPanel() {
  const t = useT();
  const busy = useKnowledge((state) => state.busy);
  return (
    <Panel
      title={t("knowledge.packs.title")}
      subtitle={t("knowledge.packs.text")}
      help="knowledge.packs"
      actions={
        <div className="flex gap-1">
          <button
            type="button"
            className="btn btn-sm"
            disabled={busy}
            onClick={() => void loadPacks()}
          >
            {t("knowledge.packs.refresh")}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={busy}
            onClick={() => void importPack()}
          >
            {t("knowledge.packs.import")}
          </button>
        </div>
      }
    >
      <div className="flex flex-col gap-4" data-testid="knowledge-packs">
        <PackList />
        <CreateForm />
      </div>
    </Panel>
  );
}
