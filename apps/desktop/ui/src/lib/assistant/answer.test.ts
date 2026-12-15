import { describe, expect, it } from "vitest";

import { citedIn, parseAnswer, parseInline } from "./answer";

describe("an answer's text", () => {
  it("has paragraphs, lists, headings, code and emphasis", () => {
    const blocks = parseAnswer(
      "# Banks\n\nA **bold** and *slanted* word with `code`.\n\n- first [c:-100:5]\n- second\n\n1. one\n2. two\n\n```\nlet x = 1;\n```",
    );
    expect(blocks.map((block) => block.kind)).toEqual([
      "heading",
      "paragraph",
      "list",
      "list",
      "code",
    ]);
    const lists = blocks.filter((block) => block.kind === "list");
    expect(lists.map((block) => block.kind === "list" && block.ordered)).toEqual([false, true]);
    expect(blocks[4]).toEqual({ kind: "code", text: "let x = 1;" });
  });

  it("turns a citation marker into a chip and nothing else into a link", () => {
    const inline = parseInline("see [c:-1001234567890:4821] and https://example.org/x");
    expect(inline[1]).toEqual({ kind: "citation", chatId: -1001234567890, msgId: 4821 });
    expect(inline.every((node) => node.kind === "citation" || node.kind === "text")).toBe(true);
  });

  it("leaves a marker with an impossible number as text", () => {
    const inline = parseInline("[c:99999999999999999999:1]");
    expect(inline).toEqual([{ kind: "text", text: "[c:99999999999999999999:1]" }]);
  });

  it("lists the distinct markers once, in order", () => {
    expect(citedIn("[c:1:2] [c:3:4] [c:1:2]")).toEqual([
      { chatId: 1, msgId: 2 },
      { chatId: 3, msgId: 4 },
    ]);
  });

  it("closes a code block that never ends and keeps hostile markup as text", () => {
    const blocks = parseAnswer("```\n<script>alert(1)</script>");
    expect(blocks).toEqual([{ kind: "code", text: "<script>alert(1)</script>" }]);
    const html = parseAnswer('<img src=x onerror=alert(1)> [x](javascript:alert(1))');
    expect(html).toHaveLength(1);
    expect(JSON.stringify(html)).toContain("<img src=x onerror=alert(1)>");
  });
});
