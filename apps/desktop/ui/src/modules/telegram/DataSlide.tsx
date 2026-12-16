import { useEffect, useState } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes, formatCount } from "@/lib/format";
import { floorText } from "@/lib/telegram/floor";
import { formatMoment } from "@/lib/telegram/format";
import { useSlideActive } from "@/modules/slideContext";
import {
  loadTelegramArchive,
  NO_CHATS,
  rebuildTelegramIndex,
  useTelegramArchive,
} from "@/store/telegram/archive";
import { loadPacks } from "@/store/knowledge";
import { loadCollector } from "@/store/telegram/collector";
import { runTelegramCheck, runTelegramExport, useTelegramData } from "@/store/telegram/data";
import { Switch } from "@/ui/controls";
import { Badge, Callout, Panel, type Tone } from "@/ui/layout";

import { IndexBanner } from "./parts";
import { PacksPanel } from "./PacksPanel";
import { UpkeepPanel } from "./UpkeepPanel";

const SEVERITY_TONE: Record<string, Tone> = {
  error: "danger",
  warning: "warning",
  info: "neutral",
};

function ChatsPanel() {
  const t = useT();
  const language = useLanguage();
  const chats = useTelegramArchive((state) => state.status?.chats) ?? NO_CHATS;
  return (
    <Panel title={t("telegram.data.chats")}>
      {chats.length === 0 ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("telegram.data.noChats")}</p>
      ) : (
        <div className="overflow-x-auto">
          <table
            className="w-full text-[length:var(--text-sm)]"
            aria-label={t("telegram.data.chats")}
          >
            <thead>
              <tr className="text-left">
                <th className="eyebrow px-2 py-1">{t("telegram.data.col.chat")}</th>
                <th className="eyebrow px-2 py-1 text-right">{t("telegram.data.col.records")}</th>
                <th className="eyebrow px-2 py-1 text-right">{t("telegram.data.col.parts")}</th>
                <th className="eyebrow px-2 py-1 text-right">{t("telegram.data.col.size")}</th>
                <th className="eyebrow px-2 py-1">{t("telegram.data.col.dates")}</th>
                <th className="eyebrow px-2 py-1">{t("telegram.data.col.floor")}</th>
              </tr>
            </thead>
            <tbody>
              {chats.map((chat) => (
                <tr
                  key={chat.chat_id}
                  className="border-t border-line align-top"
                  data-testid="telegram-data-chat"
                >
                  <td className="px-2 py-1.5 font-medium">{chat.title}</td>
                  <td className="num px-2 py-1.5 text-right">
                    {formatCount(chat.records, language)}
                  </td>
                  <td className="num px-2 py-1.5 text-right">
                    {formatCount(chat.parts, language)}
                  </td>
                  <td className="num px-2 py-1.5 text-right">
                    {formatBytes(chat.bytes, language)}
                  </td>
                  <td className="num px-2 py-1.5">
                    {chat.oldest === null || chat.newest === null ? (
                      "–"
                    ) : (
                      <>
                        <div>{formatMoment(chat.oldest, language)}</div>
                        <div>{formatMoment(chat.newest, language)}</div>
                      </>
                    )}
                  </td>
                  <td className="px-2 py-1.5" data-testid="telegram-floor">
                    {chat.floor_reason === null ? "–" : floorText(t, chat.floor_reason)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}

function CheckPanel() {
  const t = useT();
  const checking = useTelegramData((state) => state.checking);
  const issues = useTelegramData((state) => state.issues);
  return (
    <Panel
      title={t("telegram.data.check")}
      subtitle={t("telegram.data.check.text")}
      help="telegram.check"
      actions={
        <button
          type="button"
          className="btn btn-sm"
          disabled={checking}
          onClick={() => void runTelegramCheck()}
        >
          {checking ? t("telegram.data.check.running") : t("telegram.data.check.run")}
        </button>
      }
    >
      <div data-testid="telegram-check">
        {issues !== null && issues.length === 0 && (
          <Callout tone="success">{t("telegram.data.check.ok")}</Callout>
        )}
        {issues !== null && issues.length > 0 && (
          <div className="flex flex-col gap-2">
            <p className="text-[length:var(--text-sm)]">
              {t("telegram.data.check.found", { count: issues.length })}
            </p>
            <ul className="flex flex-col gap-1">
              {issues.map((issue, index) => (
                <li
                  key={index}
                  className="flex flex-wrap items-center gap-2 text-[length:var(--text-sm)]"
                >
                  <Badge tone={SEVERITY_TONE[issue.severity] ?? "neutral"}>
                    {t(`telegram.data.check.${issue.severity}`)}
                  </Badge>
                  <span className="num text-fg-3">{issue.folder}</span>
                  <span className="selectable">{issue.message}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </Panel>
  );
}

function ExportPanel() {
  const t = useT();
  const chats = useTelegramArchive((state) => state.status?.chats) ?? NO_CHATS;
  const exporting = useTelegramData((state) => state.exporting);
  const names = useTelegramData((state) => state.names);
  const done = useTelegramData((state) => state.exported);
  const [chosen, setChosen] = useState<number | null>(null);
  const chatId = chosen ?? chats[0]?.chat_id ?? null;
  return (
    <Panel title={t("telegram.data.export")} subtitle={t("telegram.data.export.text")}>
      <div className="flex flex-col gap-3" data-testid="telegram-export">
        <label className="flex max-w-sm flex-col gap-1">
          <span className="eyebrow">{t("telegram.data.export.chat")}</span>
          <select
            className="input"
            value={chatId ?? ""}
            onChange={(event) => setChosen(Number(event.target.value))}
          >
            {chats.map((chat) => (
              <option key={chat.chat_id} value={chat.chat_id}>
                {chat.title}
              </option>
            ))}
          </select>
        </label>
        <Switch
          label={t("telegram.data.export.names")}
          hint={t("telegram.data.export.names.hint")}
          help="telegram.names"
          checked={names}
          onChange={(checked) => useTelegramData.setState({ names: checked })}
        />
        <div>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            disabled={exporting || chatId === null}
            onClick={() => chatId !== null && void runTelegramExport(chatId)}
          >
            {exporting ? t("telegram.data.export.running") : t("telegram.data.export.run")}
          </button>
        </div>
        {done && (
          <Callout tone="success">
            <span className="selectable">
              {t("telegram.data.export.done", { path: done.path, records: done.records })}
            </span>
            {done.skipped > 0 && (
              <span className="block">
                {t("telegram.data.export.skipped", { count: done.skipped })}
              </span>
            )}
          </Callout>
        )}
      </div>
    </Panel>
  );
}

export function DataSlide() {
  const t = useT();
  const active = useSlideActive();
  const index = useTelegramArchive((state) => state.index);
  const isDemo = useTelegramArchive((state) => state.status?.is_demo !== false);
  useEffect(() => {
    if (!active) return;
    void loadTelegramArchive();
    void loadCollector();
    void loadPacks();
  }, [active]);

  return (
    <div className="flex flex-col gap-4" data-testid="telegram-data">
      <ChatsPanel />
      <CheckPanel />
      <UpkeepPanel />
      {isDemo ? null : <PacksPanel />}
      <ExportPanel />
      <Panel
        title={t("telegram.data.index")}
        subtitle={t("telegram.data.index.text")}
        help="telegram.index"
        actions={
          <button type="button" className="btn btn-sm" onClick={() => void rebuildTelegramIndex()}>
            {t("telegram.data.index.rebuild")}
          </button>
        }
      >
        <IndexBanner index={index} />
      </Panel>
    </div>
  );
}
