// What the collector is doing, and the switches a person has over it: start and stop,
// pause one chat or all of them, and sign out. Signing in is the wizard beside this panel;
// nothing here reaches Telegram by itself.
import { CirclePause, CirclePlay, LogOut, Pause, Play, Square } from "lucide-react";
import { useState } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { isCollecting } from "@/lib/telegram/collector";
import { formatBytes, formatCount } from "@/lib/format";
import { formatOptionalMoment } from "@/lib/telegram/format";
import { useTelegramArchive } from "@/store/telegram/archive";
import {
  pauseCollection,
  resumeCollection,
  signOut,
  startCollection,
  stopCollection,
  useTelegramCollector,
} from "@/store/telegram/collector";
import { Badge, Callout, Panel } from "@/ui/layout";
import type { Tone } from "@/ui/layout";

import { SignInWizard } from "./SignInWizard";

const TONES: Record<string, Tone> = {
  running: "success",
  paused: "warning",
  error: "danger",
  starting: "accent",
  stopping: "accent",
};

const BACKFILL = [
  "running",
  "waiting",
  "paused",
  "disk_stopped",
  "retrying",
  "done",
  "no_access",
  "idle",
] as const;

type Backfill = (typeof BACKFILL)[number];

const backfillOf = (kind: string): Backfill => BACKFILL.find((known) => known === kind) ?? "idle";

export function CollectorPanel() {
  const t = useT();
  const language = useLanguage();
  const status = useTelegramCollector((state) => state.status);
  const busy = useTelegramCollector((state) => state.busy);
  const archive = useTelegramArchive((state) => state.status);
  const [wizard, setWizard] = useState(false);

  const state = status?.state ?? "stopped";
  const chats = status?.chats ?? [];
  const needsSetup = state === "need_login" || state === "not_configured";

  if (archive?.is_demo && needsSetup) {
    return (
      <Panel title={t("telegram.collector.title")} help="telegram.collector">
        <Callout tone="warning">{t("telegram.collector.demo")}</Callout>
      </Panel>
    );
  }

  if (wizard || needsSetup) {
    return <SignInWizard onDone={() => setWizard(false)} />;
  }

  const pausedAny = chats.some((chat) => chat.paused);
  return (
    <Panel title={t("telegram.collector.title")} help="telegram.collector">
      <div className="flex flex-col gap-3" data-testid="telegram-collector">
        <div className="flex flex-wrap items-center gap-2">
          <Badge tone={TONES[state] ?? "neutral"}>{t(`telegram.collector.state.${state}`)}</Badge>
          {isCollecting(state) && (
            <>
              {pausedAny ? (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busy}
                  onClick={() => void resumeCollection(null)}
                >
                  <CirclePlay className="size-3.5" aria-hidden />
                  {t("telegram.collector.resumeAll")}
                </button>
              ) : (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busy}
                  onClick={() => void pauseCollection(null)}
                >
                  <CirclePause className="size-3.5" aria-hidden />
                  {t("telegram.collector.pauseAll")}
                </button>
              )}
              <button
                type="button"
                className="btn btn-sm"
                disabled={busy}
                onClick={() => void stopCollection()}
              >
                <Square className="size-3.5" aria-hidden />
                {t("telegram.collector.stop")}
              </button>
            </>
          )}
          {(state === "stopped" || state === "error") && (
            <>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                disabled={busy}
                onClick={() => void startCollection()}
              >
                <CirclePlay className="size-3.5" aria-hidden />
                {t("telegram.collector.start")}
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={busy}
                onClick={() => setWizard(true)}
              >
                {t("telegram.collector.signIn")}
              </button>
            </>
          )}
          <button
            type="button"
            className="btn btn-sm ml-auto"
            disabled={busy}
            onClick={() => void signOut()}
          >
            <LogOut className="size-3.5" aria-hidden />
            {t("telegram.collector.signOut")}
          </button>
        </div>

        {status?.disk && status.disk.free_bytes < status.disk.low_bytes && (
          <Callout tone="warning">
            {t("telegram.collector.lowDisk", {
              free: formatBytes(status.disk.free_bytes, language),
            })}
          </Callout>
        )}
        {status?.disk && status.disk.free_bytes >= status.disk.low_bytes && (
          <p className="text-[length:var(--text-xs)] text-fg-3">
            {t("telegram.collector.disk", {
              free: formatBytes(status.disk.free_bytes, language),
              low: formatBytes(status.disk.low_bytes, language),
            })}
          </p>
        )}
        {status?.flood_waits.map((wait) => (
          <Callout key={wait.chat_id} tone="warning">
            {t("telegram.collector.flood", { chat: wait.chat_id, seconds: wait.seconds })}
          </Callout>
        ))}
        {status?.warnings.map((warning) => (
          <Callout key={warning} tone="warning">
            {warning}
          </Callout>
        ))}

        {chats.length === 0 ? (
          <p className="text-[length:var(--text-sm)] text-fg-2">
            {t("telegram.collector.noChats")}
          </p>
        ) : (
          <div className="overflow-x-auto">
            <table
              className="w-full text-[length:var(--text-sm)]"
              aria-label={t("telegram.collector.chats")}
            >
              <thead>
                <tr className="text-left">
                  <th className="eyebrow px-2 py-1">{t("telegram.collector.col.chat")}</th>
                  <th className="eyebrow px-2 py-1">{t("telegram.collector.col.status")}</th>
                  <th className="eyebrow px-2 py-1 text-right">
                    {t("telegram.collector.col.records")}
                  </th>
                  <th className="eyebrow px-2 py-1">{t("telegram.collector.col.newest")}</th>
                  <th className="eyebrow px-2 py-1" />
                </tr>
              </thead>
              <tbody>
                {chats.map((chat) => (
                  <tr key={chat.chat_id} className="border-t border-line">
                    <td className="px-2 py-1.5 font-medium">{chat.title}</td>
                    <td className="px-2 py-1.5">
                      {chat.paused
                        ? t("telegram.collector.backfill.paused")
                        : t(`telegram.collector.backfill.${backfillOf(chat.backfill_kind)}`)}
                    </td>
                    <td className="num px-2 py-1.5 text-right">
                      {formatCount(chat.records, language)}
                    </td>
                    <td className="num px-2 py-1.5">
                      {chat.newest === null
                        ? t("telegram.overview.noMessages")
                        : formatOptionalMoment(chat.newest, language)}
                    </td>
                    <td className="px-2 py-1.5 text-right">
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={busy}
                        onClick={() =>
                          void (chat.paused
                            ? resumeCollection(chat.chat_id)
                            : pauseCollection(chat.chat_id))
                        }
                      >
                        {chat.paused ? (
                          <Play className="size-3" aria-hidden />
                        ) : (
                          <Pause className="size-3" aria-hidden />
                        )}
                        {chat.paused
                          ? t("telegram.collector.resume")
                          : t("telegram.collector.pause")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </Panel>
  );
}
