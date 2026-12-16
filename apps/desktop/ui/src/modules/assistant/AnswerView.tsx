import { AlertTriangle } from "lucide-react";
import type { ReactNode } from "react";

import type { AssistantCitationView, AssistantToolStep } from "@/api/types";
import { type AnswerBlock, type Inline, parseAnswer } from "@/lib/assistant/answer";
import { useT } from "@/i18n/useT";
import { cn } from "@/lib/cn";

export interface SourceKey {
  chatId: number;
  msgId: number;
}

interface Props {
  text: string;
  /** What the turn's citations were checked as. Without it (an answer still being written)
   * a marker is shown as one that is not yet checked. */
  citations?: AssistantCitationView[];
  /** Names behind pseudonyms (`u3` → `Ana`), added on this screen as `u3 (Ana)`. */
  names?: Record<string, string>;
  onOpenSource(source: SourceKey): void;
}

/** A pseudonym the tools hand out: `u` and a number, as a word of its own. */
const PSEUDONYM = /\b(u\d+)\b/g;

/** Text with each known pseudonym followed by its name; the rest unchanged, never markup. */
function withNames(text: string, names: Record<string, string>): string {
  return text.replace(PSEUDONYM, (alias: string) => {
    const name = names[alias];
    return name ? `${alias} (${name})` : alias;
  });
}

/** A confirmed source is a button; one no search returned is text with a warning. */
export function CitationChip({
  source,
  verified,
  onOpen,
}: {
  source: SourceKey;
  verified: boolean | null;
  onOpen(source: SourceKey): void;
}) {
  const t = useT();
  const label = `[${source.msgId}]`;
  if (verified === true) {
    return (
      <button
        type="button"
        className="mx-0.5 rounded-[var(--radius-xs)] border border-line bg-accent-soft px-1 text-[length:var(--text-xs)] text-accent hover:border-accent"
        title={t("assistant.source.confirmed")}
        data-citation="verified"
        onClick={() => onOpen(source)}
      >
        {label}
      </button>
    );
  }
  return (
    <span
      className={cn(
        "mx-0.5 inline-flex items-center gap-0.5 rounded-[var(--radius-xs)] border border-dashed border-line px-1 text-[length:var(--text-xs)]",
        verified === false ? "text-warning" : "text-fg-3",
      )}
      title={verified === false ? t("assistant.source.unconfirmed") : undefined}
      data-citation={verified === false ? "unverified" : "pending"}
    >
      {verified === false && (
        <AlertTriangle className="size-3" aria-label={t("assistant.source.unconfirmed")} />
      )}
      {label}
    </span>
  );
}

function renderInline(
  nodes: Inline[],
  verifiedOf: (source: SourceKey) => boolean | null,
  onOpen: (source: SourceKey) => void,
  names: Record<string, string>,
): ReactNode[] {
  return nodes.map((node, index) => {
    switch (node.kind) {
      case "text":
        return withNames(node.text, names);
      case "bold":
        return (
          <strong key={index}>{renderInline(node.children, verifiedOf, onOpen, names)}</strong>
        );
      case "italic":
        return <em key={index}>{renderInline(node.children, verifiedOf, onOpen, names)}</em>;
      case "code":
        return (
          <code key={index} className="rounded-[var(--radius-xs)] bg-surface-2 px-1">
            {node.text}
          </code>
        );
      case "citation": {
        const source = { chatId: node.chatId, msgId: node.msgId };
        return (
          <CitationChip key={index} source={source} verified={verifiedOf(source)} onOpen={onOpen} />
        );
      }
    }
  });
}

/** An answer drawn from the parsed tree: no HTML is ever inserted, and an address stays text. */
const NO_NAMES: Record<string, string> = {};

export function AnswerView({ text, citations, names = NO_NAMES, onOpenSource }: Props) {
  const verifiedOf = (source: SourceKey): boolean | null => {
    if (!citations) return null;
    const found = citations.find(
      (citation) => citation.chat_id === source.chatId && citation.msg_id === source.msgId,
    );
    return found ? found.verified : false;
  };
  const draw = (block: AnswerBlock, index: number): ReactNode => {
    switch (block.kind) {
      case "paragraph":
        return (
          <p key={index} className="whitespace-pre-wrap">
            {renderInline(block.children, verifiedOf, onOpenSource, names)}
          </p>
        );
      case "heading":
        return (
          <p key={index} className="font-semibold">
            {renderInline(block.children, verifiedOf, onOpenSource, names)}
          </p>
        );
      case "list": {
        const List = block.ordered ? "ol" : "ul";
        return (
          <List
            key={index}
            className={cn("space-y-1 pl-5", block.ordered ? "list-decimal" : "list-disc")}
          >
            {block.items.map((item, at) => (
              <li key={at}>{renderInline(item, verifiedOf, onOpenSource, names)}</li>
            ))}
          </List>
        );
      }
      case "code":
        return (
          <pre
            key={index}
            className="overflow-x-auto rounded-[var(--radius-sm)] bg-surface-2 p-2 text-[length:var(--text-xs)]"
          >
            {block.text}
          </pre>
        );
    }
  };
  return (
    <div
      className="flex flex-col gap-2 text-[length:var(--text-sm)]"
      data-testid="assistant-answer"
    >
      {parseAnswer(text).map(draw)}
    </div>
  );
}

/** What the assistant did to find its answer, one line each. */
export function Steps({ steps }: { steps: AssistantToolStep[] }) {
  const t = useT();
  if (steps.length === 0) return null;
  return (
    <details className="text-[length:var(--text-xs)] text-fg-2" data-testid="assistant-steps">
      <summary className="cursor-pointer select-none text-fg-3">
        {t("assistant.chat.steps", { count: steps.length })}
      </summary>
      <ol className="mt-1 list-decimal space-y-0.5 pl-5">
        {steps.map((step, index) => (
          <li key={index}>
            <span>{step.summary}</span>
            {" · "}
            <span className={step.is_error ? "text-warning" : undefined}>
              {step.is_error ? t("assistant.chat.step.failed") : step.outcome}
              {!step.is_error &&
                step.hits > 0 &&
                ` · ${t("assistant.chat.step.hits", { count: step.hits })}`}
            </span>
          </li>
        ))}
      </ol>
    </details>
  );
}
