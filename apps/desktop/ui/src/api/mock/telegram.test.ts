import { describe, expect, it } from "vitest";

import { mockArchive, mockChats, mockMessages } from "./fixtures";

import knowledgeRs from "../../../../src-tauri/src/dto/knowledge.rs?raw";
import telegramRs from "../../../../src-tauri/src/dto/telegram.rs?raw";

/** The field names of a Rust struct in `dto/*.rs`, in order. */
function fieldsOf(source: string, name: string): string[] {
  const body = new RegExp(`pub struct ${name} \\{([\\s\\S]*?)\\n\\}`).exec(source)?.[1] ?? "";
  return [...body.matchAll(/^\s*pub (\w+):/gm)].map((match) => match[1] as string);
}

describe("the mock backend answers with the shapes the Rust commands serialise", () => {
  const now = 1_796_100_000;

  it("has the fields of TelegramArchiveStatus and TelegramChatSummary, no more and no fewer", () => {
    const archive = mockArchive("demo", now);
    expect(Object.keys(archive)).toEqual(fieldsOf(telegramRs, "TelegramArchiveStatus"));
    const chat = mockChats(now, archive.root)[0];
    expect(Object.keys(chat ?? {})).toEqual(fieldsOf(telegramRs, "TelegramChatSummary"));
  });

  it("is invented, in three chats and a few dozen dated messages", () => {
    const messages = mockMessages(now);
    expect(new Set(messages.map((message) => message.chat_id)).size).toBe(3);
    expect(messages.length).toBeGreaterThan(100);
    expect(messages.every((message) => message.date < now)).toBe(true);
    const week = messages.filter((message) => message.date > now - 7 * 86_400);
    expect(week.length).toBeGreaterThan(5);
    expect(mockArchive("default", now).chats).toEqual([]);
    expect(mockArchive("default", now).exists).toBe(false);
  });

  it("keeps the Rust DTOs of the search in the field order the types declare", () => {
    expect(fieldsOf(knowledgeRs, "KnowledgeHit")).toEqual([
      "chat_id",
      "chat_title",
      "msg_id",
      "date",
      "text",
      "edited",
      "deleted",
      "reply_to",
      "media_type",
      "link",
    ]);
    expect(fieldsOf(knowledgeRs, "KnowledgePage")).toEqual([
      "hits",
      "total",
      "total_is_exact",
      "searched_only_newest",
      "periods",
      "index",
    ]);
    expect(fieldsOf(knowledgeRs, "KnowledgeIndexStatus")).toEqual([
      "state",
      "indexed",
      "total",
      "postponed",
      "error_code",
    ]);
    expect(fieldsOf(knowledgeRs, "KnowledgeContext")).toEqual([
      "chat_id",
      "chat_title",
      "messages",
    ]);
    expect(fieldsOf(knowledgeRs, "KnowledgeContextMessage")).toEqual([
      "msg_id",
      "date",
      "text",
      "edited",
      "deleted",
      "reply_to",
      "is_target",
    ]);
    expect(fieldsOf(knowledgeRs, "KnowledgeResolvedPeriod")).toEqual([
      "since",
      "until",
      "time_zone",
      "label",
      "source",
    ]);
    expect(fieldsOf(telegramRs, "TelegramCheckIssue")).toEqual([
      "chat_id",
      "folder",
      "severity",
      "message",
    ]);
    expect(fieldsOf(telegramRs, "TelegramExportResult")).toEqual(["path", "records", "skipped"]);
  });

  it("never gives a hit a sender", () => {
    expect(fieldsOf(knowledgeRs, "KnowledgeHit")).not.toContain("sender_id");
    expect(fieldsOf(knowledgeRs, "KnowledgeContextMessage")).not.toContain("sender_name");
  });
});
