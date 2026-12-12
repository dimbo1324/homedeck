import { highlightPieces } from "@/lib/telegram/highlight";

/** A message's text. It was written by a stranger, so it is only ever put on the page as
 * text, never as markup, and the words searched for are marked with `<mark>`. */
export function MessageText({ text, terms }: { text: string; terms: string[] }) {
  return (
    <span
      className="selectable whitespace-pre-wrap break-words"
      data-testid="telegram-message-text"
    >
      {highlightPieces(text, terms).map((piece, index) =>
        piece.marked ? (
          <mark key={index} className="rounded-[2px] bg-accent-soft px-0.5 text-fg">
            {piece.text}
          </mark>
        ) : (
          piece.text
        ),
      )}
    </span>
  );
}
