import { Copy, DownloadCloud, Square } from "lucide-react";

import type { TranscribeUpdateCheck } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { copyText } from "@/lib/clipboard";
import { describeCommandError } from "@/lib/commandErrors";
import { formatBytes } from "@/lib/format";
import { phaseLabel, stateLabel } from "@/lib/transcribe/codes";
import { formatIsoUtc, shortSha } from "@/lib/transcribe/format";
import { pushToast } from "@/store/toasts";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import { useTranscribeSetup } from "@/store/transcribe/setup";
import {
  applyUpdates,
  cancelUpdate,
  runCheck,
  selectedCount,
  toggleCatalog,
  toggleEngine,
  toggleFile,
  useTranscribeUpdates,
} from "@/store/transcribe/updates";
import { Badge, Callout, Panel, ProgressBar, type Tone } from "@/ui/layout";

import { Check } from "./fields";

const STATE_TONE: Record<string, Tone> = {
  up_to_date: "success",
  update_available: "accent",
  not_installed: "warning",
  unknown: "neutral",
};

const actionable = (state: string): boolean =>
  state === "update_available" || state === "not_installed";

function StateBadge({ state }: { state: string }) {
  const t = useT();
  return <Badge tone={STATE_TONE[state] ?? "neutral"}>{stateLabel(t, state)}</Badge>;
}

function CheckRows({ check }: { check: TranscribeUpdateCheck }) {
  const t = useT();
  const language = useLanguage();
  const engines = useTranscribeUpdates((state) => state.engines);
  const files = useTranscribeUpdates((state) => state.files);
  const catalog = useTranscribeUpdates((state) => state.catalog);
  const size = (bytes: number | null) => (bytes === null ? "–" : formatBytes(bytes, language));
  return (
    <ul className="flex flex-col" data-testid="transcribe-update-rows">
      {check.engines.map((engine) => (
        <li key={engine.build} className="tx-row">
          <Check
            label={t("transcribe.updates.engine", {
              build: t(`transcribe.engine.${engine.build}`),
            })}
            checked={engines.includes(engine.build)}
            disabled={!actionable(engine.state)}
            onChange={() => toggleEngine(engine.build)}
          />
          <span className="num min-w-0 flex-1 text-right text-[length:var(--text-xs)] text-fg-3">
            {engine.installed_version ?? "–"} → {engine.latest_version ?? "–"} ·{" "}
            {size(engine.size_bytes)}
            {engine.sha256 && ` · ${shortSha(engine.sha256)}`}
          </span>
          <StateBadge state={engine.state} />
          {engine.error && (
            <span className="text-[length:var(--text-xs)] text-danger">{engine.error}</span>
          )}
        </li>
      ))}
      {check.files.map((file) => (
        <li key={file.id} className="tx-row">
          <Check
            label={file.title}
            checked={files.includes(file.id)}
            disabled={!actionable(file.state)}
            onChange={() => toggleFile(file.id)}
          />
          <Badge>{t(`transcribe.updates.kind.${file.kind}`)}</Badge>
          <span className="num min-w-0 flex-1 text-right text-[length:var(--text-xs)] text-fg-3">
            {shortSha(file.installed_sha256)} → {shortSha(file.latest_sha256)} ·{" "}
            {size(file.size_bytes)}
            {file.revision && ` · ${shortSha(file.revision)}`}
          </span>
          <StateBadge state={file.state} />
          {file.error && (
            <span className="text-[length:var(--text-xs)] text-danger">{file.error}</span>
          )}
        </li>
      ))}
      <li className="tx-row">
        <Check
          label={t("transcribe.updates.catalog")}
          checked={catalog}
          disabled={!actionable(check.catalog.state)}
          onChange={toggleCatalog}
        />
        <span className="num min-w-0 flex-1 text-right text-[length:var(--text-xs)] text-fg-3">
          {shortSha(check.catalog.installed_sha256)} → {shortSha(check.catalog.latest_sha256)}
          {check.catalog.added_models.length > 0 &&
            ` · ${t("transcribe.updates.added", { count: check.catalog.added_models.length })}`}
        </span>
        <StateBadge state={check.catalog.state} />
        {check.catalog.error && (
          <span className="text-[length:var(--text-xs)] text-danger">{check.catalog.error}</span>
        )}
      </li>
    </ul>
  );
}

function itemName(
  t: ReturnType<typeof useT>,
  item: string,
  check: TranscribeUpdateCheck | null,
  titles: Record<string, string>,
): string {
  if (item === "gpu" || item === "cpu")
    return t("transcribe.updates.engine", { build: t(`transcribe.engine.${item}`) });
  if (item === "catalog") return t("transcribe.updates.catalog");
  const fromCheck = check?.files.find((file) => file.id === item)?.title;
  return fromCheck ?? titles[item] ?? item;
}

function ApplyProgress() {
  const t = useT();
  const language = useLanguage();
  const items = useTranscribeUpdates((state) => state.items);
  const order = useTranscribeUpdates((state) => state.order);
  const check = useTranscribeUpdates((state) => state.check);
  const status = useTranscribeSetup((state) => state.status);
  const titles = Object.fromEntries([
    ...(status?.models ?? []).map((model) => [model.id, model.title]),
    ...(status?.companions ?? []).map((companion) => [companion.id, companion.title]),
  ]) as Record<string, string>;
  if (order.length === 0) return null;
  return (
    <ul className="flex flex-col gap-2" data-testid="transcribe-update-progress">
      {order.map((key) => {
        const event = items[key];
        if (!event) return null;
        const value =
          event.phase === "done"
            ? 100
            : event.bytes_total && event.bytes_total > 0
              ? (event.bytes_done / event.bytes_total) * 100
              : null;
        return (
          <li key={key} className="flex flex-col gap-1">
            <div className="flex items-center gap-2 text-[length:var(--text-sm)]">
              <span className="min-w-0 flex-1 truncate font-medium">
                {itemName(t, key, check, titles)}{" "}
                <span className="text-fg-3">
                  ({event.index}/{event.total})
                </span>
              </span>
              <Badge
                tone={
                  event.phase === "failed"
                    ? "danger"
                    : event.phase === "done"
                      ? "success"
                      : "accent"
                }
              >
                {phaseLabel(t, event.phase)}
              </Badge>
              <span className="num text-[length:var(--text-xs)] text-fg-3">
                {formatBytes(event.bytes_done, language)}
                {event.bytes_total !== null && ` / ${formatBytes(event.bytes_total, language)}`}
              </span>
            </div>
            <ProgressBar value={value} label={itemName(t, key, check, titles)} />
          </li>
        );
      })}
    </ul>
  );
}

function ApplyResult() {
  const t = useT();
  const report = useTranscribeUpdates((state) => state.report);
  const failure = useTranscribeUpdates((state) => state.failure);
  const check = useTranscribeUpdates((state) => state.check);
  const status = useTranscribeSetup((state) => state.status);
  if (failure)
    return (
      <Callout tone="danger">
        {describeCommandError(t, failure) || t("transcribe.update.failed")}
      </Callout>
    );
  if (!report) return null;
  const title = (item: string) =>
    itemName(
      t,
      item,
      check,
      Object.fromEntries((status?.models ?? []).map((m) => [m.id, m.title])),
    );
  return (
    <div className="flex flex-col gap-2" data-testid="transcribe-update-result">
      {report.cancelled && <Callout tone="warning">{t("transcribe.updates.cancelled")}</Callout>}
      <ul className="flex flex-col gap-1">
        {report.items.map((item) => (
          <li
            key={item.item}
            className="flex flex-wrap items-center gap-2 text-[length:var(--text-sm)]"
          >
            <Badge tone={item.ok ? "success" : "danger"}>
              {item.ok ? t("transcribe.updates.ok") : t("transcribe.updates.failed")}
            </Badge>
            <span className="font-medium">{title(item.item)}</span>
            {item.installed && <span className="num text-fg-3">{shortSha(item.installed)}</span>}
            {!item.ok && (
              <span className="text-danger">
                {describeCommandError(t, {
                  code: item.error_code ?? undefined,
                  message: item.error ?? "",
                })}
              </span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function NewsErrors({ check }: { check: TranscribeUpdateCheck }) {
  const t = useT();
  const errors = check.news_errors ?? [];
  if (errors.length === 0) return null;
  return (
    <div className="text-[length:var(--text-xs)] text-warning" data-testid="transcribe-news-errors">
      <p>{t("transcribe.updates.news.unread")}</p>
      <ul>
        {errors.map((error) => (
          <li key={error} className="selectable break-all">
            {error}
          </li>
        ))}
      </ul>
    </div>
  );
}

function News({ check }: { check: TranscribeUpdateCheck }) {
  const t = useT();
  if (check.news.length === 0)
    return (
      <>
        <p className="text-[length:var(--text-sm)] text-fg-3">
          {t("transcribe.updates.news.none")}
        </p>
        <NewsErrors check={check} />
      </>
    );
  return (
    <>
      <NewsErrors check={check} />
      <ul className="flex flex-col" data-testid="transcribe-news">
        {check.news.map((item) => (
          <li key={item.url} className="tx-row">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <Badge>{t(`transcribe.news.${item.kind}`)}</Badge>
                <span className="font-medium">{item.title}</span>
              </div>
              <div className="num selectable break-all text-[length:var(--text-xs)] text-fg-3">
                {item.url}
              </div>
              {item.published_utc && (
                <div className="num text-[length:var(--text-2xs)] text-fg-3">
                  {formatIsoUtc(item.published_utc)}
                </div>
              )}
            </div>
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() =>
                void copyText(item.url).then((copied) =>
                  pushToast(
                    copied ? "success" : "warning",
                    copied ? "transcribe.copied" : "transcribe.copyFailed",
                  ),
                )
              }
            >
              <Copy className="size-3" aria-hidden />
              {t("transcribe.updates.copyLink")}
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}

export function UpdatesPanel() {
  const t = useT();
  const state = useTranscribeUpdates();
  const busy = useTranscribeBusy();
  const count = selectedCount(state);
  return (
    <Panel
      title={t("transcribe.updates.title")}
      help="transcribe.updates"
      actions={
        <button
          type="button"
          className="btn btn-primary btn-sm"
          disabled={busy || state.checking}
          onClick={() => void runCheck()}
        >
          <DownloadCloud className="size-3.5" aria-hidden />
          {state.checking ? t("transcribe.updates.checking") : t("transcribe.updates.check")}
        </button>
      }
    >
      <Callout tone="accent">{t("transcribe.updates.network")}</Callout>
      {state.checkFailure && (
        <Callout tone="danger">
          {describeCommandError(t, state.checkFailure) || t("transcribe.updates.checkFailed")}
        </Callout>
      )}
      {state.check && (
        <>
          <p className="num text-[length:var(--text-xs)] text-fg-3">
            {t("transcribe.updates.checkedAt", { time: formatIsoUtc(state.check.checked_utc) })}
          </p>
          <CheckRows check={state.check} />
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy || count === 0}
              onClick={() => void applyUpdates()}
            >
              {t("transcribe.updates.apply", { count })}
            </button>
          </div>
          <h4 className="eyebrow">{t("transcribe.updates.news")}</h4>
          <News check={state.check} />
        </>
      )}
      {state.applying && (
        <button
          type="button"
          className="btn btn-danger btn-sm w-fit"
          disabled={state.cancelling}
          onClick={() => void cancelUpdate()}
        >
          <Square className="size-3" aria-hidden />
          {state.cancelling ? t("transcribe.cancelling") : t("transcribe.cancel")}
        </button>
      )}
      <ApplyProgress />
      <ApplyResult />
    </Panel>
  );
}
