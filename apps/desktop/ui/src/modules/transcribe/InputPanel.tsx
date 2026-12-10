import { FilePlus2, FolderPlus, Trash2, X } from "lucide-react";

import type { TranscribeDiscoveredInput } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes } from "@/lib/format";
import { problemText } from "@/lib/transcribe/codes";
import { formatOptionalClock } from "@/lib/transcribe/format";
import { languageCodes } from "@/lib/transcribe/languages";
import {
  chooseFiles,
  chooseFolder,
  clearInputs,
  removeInput,
  restoreInputs,
  setChoice,
  setRecursive,
  useTranscribeSetup,
} from "@/store/transcribe/setup";
import { Switch } from "@/ui/controls";
import { Badge, EmptyState, Panel } from "@/ui/layout";
import { VirtualList } from "@/ui/VirtualList";

import { LanguageSelect } from "./fields";

const ROW_HEIGHT = 46;

function FileRow({ entry, codes }: { entry: TranscribeDiscoveredInput; codes: string[] }) {
  const t = useT();
  const language = useLanguage();
  const choice = useTranscribeSetup((state) => state.choices[entry.path]);
  return (
    <div
      role="listitem"
      className="tx-file-row"
      style={{ height: ROW_HEIGHT }}
      data-testid="transcribe-file"
      data-problem={entry.problem ? "true" : "false"}
    >
      <div className="min-w-0 flex-1">
        <div className="truncate text-[length:var(--text-sm)] font-medium" title={entry.path}>
          {entry.name}
        </div>
        <div className="num flex gap-3 text-[length:var(--text-xs)] text-fg-3">
          <span>{formatBytes(entry.size_bytes, language)}</span>
          <span>{formatOptionalClock(entry.duration_secs)}</span>
        </div>
      </div>
      {entry.problem && <Badge tone="danger">{problemText(t, entry.problem)}</Badge>}
      <LanguageSelect
        className="select tx-file-language"
        codes={codes}
        value={choice?.language ?? ""}
        inherit={t("transcribe.files.sameLanguage")}
        label={t("transcribe.files.languageOf", { name: entry.name })}
        onChange={(code) => setChoice(entry.path, { language: code || null })}
      />
      <button
        type="button"
        className="btn btn-ghost btn-sm btn-icon"
        aria-label={t("transcribe.files.remove", { name: entry.name })}
        title={t("transcribe.files.remove", { name: entry.name })}
        onClick={() => removeInput(entry.path)}
      >
        <X className="size-3.5" aria-hidden />
      </button>
    </div>
  );
}

export function InputPanel() {
  const t = useT();
  const found = useTranscribeSetup((state) => state.found);
  const removed = useTranscribeSetup((state) => state.removed);
  const hasRoots = useTranscribeSetup((state) => state.roots.length > 0);
  const discovering = useTranscribeSetup((state) => state.discovering);
  const recursive = useTranscribeSetup((state) => state.settings.recursive);
  const status = useTranscribeSetup((state) => state.status);
  const codes = languageCodes(status);
  const visible = found.filter((entry) => !removed.includes(entry.path));

  return (
    <Panel
      title={t("transcribe.files.title")}
      help="transcribe.files"
      actions={
        <>
          <button type="button" className="btn btn-sm" onClick={() => void chooseFiles()}>
            <FilePlus2 className="size-3.5" aria-hidden />
            {t("transcribe.files.addFiles")}
          </button>
          <button type="button" className="btn btn-sm" onClick={() => void chooseFolder()}>
            <FolderPlus className="size-3.5" aria-hidden />
            {t("transcribe.files.addFolder")}
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            disabled={!hasRoots}
            onClick={clearInputs}
          >
            <Trash2 className="size-3.5" aria-hidden />
            {t("transcribe.files.clear")}
          </button>
        </>
      }
    >
      <Switch
        label={t("transcribe.files.recursive")}
        hint={t("transcribe.files.recursive.hint")}
        checked={recursive}
        onChange={setRecursive}
      />
      {visible.length === 0 ? (
        <EmptyState
          icon={FilePlus2}
          title={discovering ? t("transcribe.files.searching") : t("transcribe.files.empty")}
          text={discovering ? undefined : t("transcribe.files.empty.text")}
        />
      ) : (
        <div className="flex h-[300px] min-h-0 flex-col" data-testid="transcribe-files">
          <VirtualList
            count={visible.length}
            rowHeight={ROW_HEIGHT}
            label={t("transcribe.files.title")}
            renderRow={(index) => {
              const entry = visible[index];
              return entry ? <FileRow key={entry.path} entry={entry} codes={codes} /> : null;
            }}
          />
        </div>
      )}
      {removed.length > 0 && (
        <button type="button" className="btn btn-ghost btn-sm w-fit" onClick={restoreInputs}>
          {t("transcribe.files.restore", { count: removed.length })}
        </button>
      )}
    </Panel>
  );
}
