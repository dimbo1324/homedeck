// The archive's upkeep on the Data slide: trimming the oldest history (always previewed
// before anything is deleted), digging deeper for older history, a recheck against Telegram
// and a repair. Each goes through the running collector when there is one.
import type { TelegramTrimShare } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes, formatCount } from "@/lib/format";
import { isCollecting } from "@/lib/telegram/collector";
import { TELEGRAM_TRIM_SHARES } from "@/lib/telegram/upkeep";
import { NO_CHATS, useTelegramArchive } from "@/store/telegram/archive";
import { useTelegramCollector } from "@/store/telegram/collector";
import {
  chooseTrim,
  confirmTrim,
  digDeeper,
  previewTrim,
  recheckNow,
  repairArchive,
  useTelegramUpkeep,
} from "@/store/telegram/upkeep";
import { Callout, Panel } from "@/ui/layout";

const EVERY_CHAT = "";

function ChatChoice({
  id,
  value,
  onChange,
}: {
  id: string;
  value: number | null;
  onChange: (chat: number | null) => void;
}) {
  const t = useT();
  const chats = useTelegramArchive((state) => state.status?.chats) ?? NO_CHATS;
  return (
    <label className="flex max-w-sm flex-col gap-1" htmlFor={id}>
      <span className="eyebrow">{t("telegram.upkeep.chat")}</span>
      <select
        id={id}
        className="input"
        value={value === null ? EVERY_CHAT : String(value)}
        onChange={(event) =>
          onChange(event.target.value === EVERY_CHAT ? null : Number(event.target.value))
        }
      >
        <option value={EVERY_CHAT}>{t("telegram.upkeep.everyChat")}</option>
        {chats.map((chat) => (
          <option key={chat.chat_id} value={chat.chat_id}>
            {chat.title}
          </option>
        ))}
      </select>
    </label>
  );
}

function TrimBlock() {
  const t = useT();
  const language = useLanguage();
  const working = useTelegramUpkeep((state) => state.working);
  const share = useTelegramUpkeep((state) => state.trimShare);
  const chat = useTelegramUpkeep((state) => state.trimChat);
  const preview = useTelegramUpkeep((state) => state.trimPreview);
  const trimmed = useTelegramUpkeep((state) => state.trimmed);
  return (
    <section className="flex flex-col gap-3" data-testid="telegram-trim">
      <h3 className="text-[length:var(--text-sm)] font-semibold">{t("telegram.upkeep.trim")}</h3>
      <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.upkeep.trim.text")}</p>
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1" htmlFor="telegram-trim-share">
          <span className="eyebrow">{t("telegram.upkeep.trim.share")}</span>
          <select
            id="telegram-trim-share"
            className="input"
            value={share}
            onChange={(event) => chooseTrim(Number(event.target.value) as TelegramTrimShare, chat)}
          >
            {TELEGRAM_TRIM_SHARES.map((option) => (
              <option key={option} value={option}>
                {t("telegram.upkeep.trim.percent", { percent: option })}
              </option>
            ))}
          </select>
        </label>
        <ChatChoice
          id="telegram-trim-chat"
          value={chat}
          onChange={(next) => chooseTrim(share, next)}
        />
        <button
          type="button"
          className="btn btn-sm"
          disabled={working}
          onClick={() => void previewTrim()}
        >
          {t("telegram.upkeep.trim.preview")}
        </button>
      </div>
      {preview !== null && (
        <Callout tone="warning">
          <span className="block">
            {t("telegram.upkeep.trim.wouldDelete", {
              records: formatCount(preview.records, language),
              parts: formatCount(preview.parts, language),
              size: formatBytes(preview.bytes, language),
            })}
          </span>
          {preview.records > 0 && (
            <button
              type="button"
              className="btn btn-sm btn-danger mt-2"
              disabled={working}
              onClick={() => void confirmTrim()}
            >
              {t("telegram.upkeep.trim.confirm")}
            </button>
          )}
        </Callout>
      )}
      {trimmed !== null && (
        <Callout tone="success">
          {t("telegram.upkeep.trim.done", {
            records: formatCount(trimmed.records, language),
            size: formatBytes(trimmed.bytes, language),
          })}
        </Callout>
      )}
    </section>
  );
}

function CollectorActions() {
  const t = useT();
  const working = useTelegramUpkeep((state) => state.working);
  const repaired = useTelegramUpkeep((state) => state.repaired);
  const collector = useTelegramCollector((state) => state.status?.state);
  const running = isCollecting(collector);
  return (
    <section className="flex flex-col gap-3" data-testid="telegram-upkeep-actions">
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className="btn btn-sm"
          disabled={working || !running}
          title={running ? undefined : t("telegram.upkeep.recheck.needCollector")}
          onClick={() => void recheckNow(null)}
        >
          {t("telegram.upkeep.recheck")}
        </button>
        <button
          type="button"
          className="btn btn-sm"
          disabled={working}
          onClick={() => void digDeeper(null)}
        >
          {t("telegram.upkeep.deeper")}
        </button>
        <button
          type="button"
          className="btn btn-sm"
          disabled={working}
          onClick={() => void repairArchive()}
        >
          {t("telegram.upkeep.repair")}
        </button>
      </div>
      <p className="text-[length:var(--text-xs)] text-fg-3">{t("telegram.upkeep.actions.text")}</p>
      {repaired !== null && (
        <Callout
          tone={repaired.some((issue) => issue.severity === "error") ? "warning" : "success"}
        >
          {repaired.length === 0
            ? t("telegram.upkeep.repair.clean")
            : t("telegram.upkeep.repair.done", { count: repaired.length })}
        </Callout>
      )}
    </section>
  );
}

export function UpkeepPanel() {
  const t = useT();
  const isDemo = useTelegramArchive((state) => state.status?.is_demo === true);
  return (
    <Panel title={t("telegram.upkeep.title")} help="telegram.upkeep">
      {isDemo ? (
        <Callout tone="neutral">{t("telegram.upkeep.demo")}</Callout>
      ) : (
        <div className="flex flex-col gap-5">
          <TrimBlock />
          <CollectorActions />
        </div>
      )}
    </Panel>
  );
}
