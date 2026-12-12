// Marks where a query's words occur in a message. It compares the way the index does in
// spirit: letter case and accents are ignored. The index's own key is built in Rust; this
// only decides which stretches of the shown text to emphasise, and it never changes the text.

export interface Range {
  start: number;
  end: number;
}

/** Lower case with accents removed, one character at a time, so that positions can be mapped
 * back to the original text. */
function foldChar(character: string): string {
  return character.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

function fold(text: string): { folded: string; origin: number[] } {
  let folded = "";
  const origin: number[] = [];
  let position = 0;
  for (const character of text) {
    for (const letter of foldChar(character)) {
      folded += letter;
      for (let unit = 0; unit < letter.length; unit += 1) origin.push(position);
    }
    position += character.length;
  }
  return { folded, origin };
}

/** The words and quoted phrases of a query that a message must contain: no exclusions, no
 * `name:value` filters, no operators. */
export function searchTerms(query: string): string[] {
  const terms: string[] = [];
  const pattern = /(-?)"([^"]*)"|(\S+)/g;
  for (const match of query.matchAll(pattern)) {
    if (match[2] !== undefined) {
      if (match[1] === "" && match[2].trim() !== "") terms.push(match[2].trim());
      continue;
    }
    const word = (match[3] ?? "").replace(/^\(+|\)+$/g, "");
    if (word === "" || word.startsWith("-") || word === "|") continue;
    if (/^(OR)$/.test(word) || /^[a-z]+:/i.test(word)) continue;
    terms.push(word);
  }
  return terms;
}

/** Where `terms` occur in `text`, as merged ranges of the original text. */
export function highlightRanges(text: string, terms: string[]): Range[] {
  const { folded, origin } = fold(text);
  const found: Range[] = [];
  for (const term of terms) {
    const needle = fold(term).folded;
    if (needle === "") continue;
    let from = 0;
    for (;;) {
      const at = folded.indexOf(needle, from);
      if (at < 0) break;
      const last = origin[at + needle.length - 1] ?? 0;
      const lastLength = [...text.slice(last)][0]?.length ?? 1;
      found.push({ start: origin[at] ?? 0, end: last + lastLength });
      from = at + needle.length;
    }
  }
  found.sort((a, b) => a.start - b.start || a.end - b.end);
  const merged: Range[] = [];
  for (const range of found) {
    const previous = merged.at(-1);
    if (previous && range.start <= previous.end) previous.end = Math.max(previous.end, range.end);
    else merged.push({ ...range });
  }
  return merged;
}

export interface Piece {
  text: string;
  marked: boolean;
}

export function highlightPieces(text: string, terms: string[]): Piece[] {
  const pieces: Piece[] = [];
  let at = 0;
  for (const range of highlightRanges(text, terms)) {
    if (range.start > at) pieces.push({ text: text.slice(at, range.start), marked: false });
    pieces.push({ text: text.slice(range.start, range.end), marked: true });
    at = range.end;
  }
  if (at < text.length) pieces.push({ text: text.slice(at), marked: false });
  return pieces;
}

/** The position a backend query error names, `(character N)`, or null. */
export function queryErrorPosition(message: string): number | null {
  const match = /\(character (\d+)\)\s*$/.exec(message);
  return match ? Number(match[1]) : null;
}
