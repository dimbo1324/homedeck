// A model's answer, turned into a small tree the screen draws as React elements. It is text
// written by a machine from text written by strangers, so nothing in it is ever HTML, a link or
// a script: the tree has paragraphs, lists, headings, code, emphasis and citation markers, and
// everything else, an address included, stays plain text.

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "bold"; children: Inline[] }
  | { kind: "italic"; children: Inline[] }
  | { kind: "code"; text: string }
  | { kind: "citation"; chatId: number; msgId: number };

export type AnswerBlock =
  | { kind: "paragraph"; children: Inline[] }
  | { kind: "heading"; level: 1 | 2 | 3; children: Inline[] }
  | { kind: "list"; ordered: boolean; items: Inline[][] }
  | { kind: "code"; text: string };

export const MARKER = /\[c:(-?\d+):(\d+)\]/g;

const INLINE = /\[c:(-?\d+):(\d+)\]|`([^`\n]+)`|\*\*([^*\n]+)\*\*|\*([^*\s][^*\n]*?)\*/g;

export function parseInline(text: string): Inline[] {
  const out: Inline[] = [];
  let last = 0;
  for (const match of text.matchAll(INLINE)) {
    const at = match.index ?? 0;
    if (at > last) out.push({ kind: "text", text: text.slice(last, at) });
    if (match[1] !== undefined && match[2] !== undefined) {
      const chatId = Number(match[1]);
      const msgId = Number(match[2]);
      if (Number.isSafeInteger(chatId) && Number.isSafeInteger(msgId)) {
        out.push({ kind: "citation", chatId, msgId });
      } else {
        out.push({ kind: "text", text: match[0] });
      }
    } else if (match[3] !== undefined) {
      out.push({ kind: "code", text: match[3] });
    } else if (match[4] !== undefined) {
      out.push({ kind: "bold", children: parseInline(match[4]) });
    } else if (match[5] !== undefined) {
      out.push({ kind: "italic", children: parseInline(match[5]) });
    }
    last = at + match[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
  return out;
}

const HEADING = /^(#{1,3})\s+(.*)$/;
const BULLET = /^\s*[-*]\s+(.*)$/;
const NUMBERED = /^\s*\d+[.)]\s+(.*)$/;

export function parseAnswer(text: string): AnswerBlock[] {
  const blocks: AnswerBlock[] = [];
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  let paragraph: string[] = [];
  let list: { ordered: boolean; items: Inline[][] } | null = null;

  const flushParagraph = () => {
    if (paragraph.length > 0) {
      blocks.push({ kind: "paragraph", children: parseInline(paragraph.join("\n")) });
      paragraph = [];
    }
  };
  const flushList = () => {
    if (list) {
      blocks.push({ kind: "list", ordered: list.ordered, items: list.items });
      list = null;
    }
  };

  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    if (line.trimStart().startsWith("```")) {
      flushParagraph();
      flushList();
      const code: string[] = [];
      index += 1;
      while (index < lines.length && !(lines[index] ?? "").trimStart().startsWith("```")) {
        code.push(lines[index] ?? "");
        index += 1;
      }
      blocks.push({ kind: "code", text: code.join("\n") });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      flushParagraph();
      flushList();
      blocks.push({
        kind: "heading",
        level: (heading[1] as string).length as 1 | 2 | 3,
        children: parseInline(heading[2] ?? ""),
      });
      continue;
    }
    const bullet = BULLET.exec(line);
    const numbered = bullet ? null : NUMBERED.exec(line);
    const item = bullet ?? numbered;
    if (item) {
      flushParagraph();
      const ordered = numbered !== null;
      if (list && list.ordered !== ordered) flushList();
      list ??= { ordered, items: [] };
      list.items.push(parseInline(item[1] ?? ""));
      continue;
    }
    if (line.trim() === "") {
      flushParagraph();
      flushList();
      continue;
    }
    flushList();
    paragraph.push(line);
  }
  flushParagraph();
  flushList();
  return blocks;
}

/** The distinct citation markers of a text, in order of appearance. */
export function citedIn(text: string): Array<{ chatId: number; msgId: number }> {
  const seen = new Set<string>();
  const found: Array<{ chatId: number; msgId: number }> = [];
  for (const match of text.matchAll(MARKER)) {
    const key = `${match[1]}:${match[2]}`;
    if (seen.has(key)) continue;
    seen.add(key);
    found.push({ chatId: Number(match[1]), msgId: Number(match[2]) });
  }
  return found;
}
