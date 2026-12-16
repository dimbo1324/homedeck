import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { chooseTelegramArchive, useTelegramArchive } from "@/store/telegram/archive";
import { callsOf, renderApp, resetStores, slideElement } from "@/test/harness";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };

async function openKnowledge() {
  const rendered = await renderApp(
    {},
    { activeModule: "assistant", slideByModule: { assistant: "knowledge" } },
  );
  await screen.findByTestId("assistant-knowledge");
  return rendered;
}

describe("the Knowledge slide", () => {
  it("writes a note only when Save is pressed, then lists it", async () => {
    const { mock } = await openKnowledge();
    const slide = slideElement("knowledge");
    await userEvent.click(within(slide).getByRole("button", { name: "New note" }));
    const editor = await screen.findByTestId("knowledge-note-editor");
    await userEvent.type(within(editor).getByLabelText("Title"), "Bank X");
    await userEvent.type(within(editor).getByLabelText("Text (Markdown)"), "Opens without ВНЖ");
    await userEvent.type(within(editor).getByLabelText("Tags"), "banks, docs");
    expect(callsOf(mock, "knowledge_save_note")).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf(mock, "knowledge_save_note")).toHaveLength(1));
    const sent = callsOf(mock, "knowledge_save_note")[0]?.args?.note as Record<string, unknown>;
    expect(sent.tags).toEqual(["banks", "docs"]);
    expect(sent.from_assistant).toBe(false);
    expect(await within(slide).findByText("Bank X")).toBeInTheDocument();
    expect(screen.queryByTestId("knowledge-note-editor")).toBeNull();
  });

  it("lists the topics and opens a search on one", async () => {
    await openKnowledge();
    const topics = await within(slideElement("knowledge")).findByTestId("knowledge-topics");
    expect(within(topics).getByText("Banks")).toBeInTheDocument();
    await userEvent.click(
      within(topics).getAllByRole("button", { name: "Search" })[0] as HTMLElement,
    );
    await screen.findByTestId("telegram-search");
  });

  it("switches a pack on for the assistant", async () => {
    const { mock } = await openKnowledge();
    await act(async () => {
      await chooseTelegramArchive({ kind: "path", path: "C:\\archive" });
    });
    await waitFor(() => expect(useTelegramArchive.getState().status).not.toBeNull(), TIMEOUT);
    const seen = await within(slideElement("knowledge")).findByTestId("knowledge-seen-packs");
    await userEvent.click(within(seen).getByRole("switch", { name: /Uruguay banks 2024/ }));
    await waitFor(() =>
      expect(callsOf(mock, "knowledge_pack_mount").map((call) => call.args)).toEqual([
        { id: "uruguay-banks-2024", mounted: true },
      ]),
    );
  });
});

describe("Save to knowledge from an answer", () => {
  it("opens a draft with the answer and its confirmed sources, saved only on Save", async () => {
    const { mock } = await renderApp(
      {},
      { activeModule: "assistant", slideByModule: { assistant: "chat" } },
    );
    await screen.findByTestId("assistant-chat");
    await userEvent.click(
      await screen.findByRole("button", { name: "Use the demo archive" }, TIMEOUT),
    );
    await waitFor(
      () => expect(useTelegramArchive.getState().status?.chats).toHaveLength(3),
      TIMEOUT,
    );
    await userEvent.type(
      await screen.findByLabelText("Your question", {}, TIMEOUT),
      "Who reads a book in the last 30 days?",
    );
    await userEvent.click(screen.getByRole("button", { name: "Send" }));
    const save = await screen.findByRole("button", { name: "Save to knowledge" }, TIMEOUT);
    await userEvent.click(save);
    const editor = await screen.findByTestId("knowledge-note-editor");
    expect(within(editor).getByLabelText("Title")).toHaveValue(
      "Who reads a book in the last 30 days?",
    );
    expect(within(editor).getByText(/Drafted from an answer/)).toBeInTheDocument();
    expect(callsOf(mock, "knowledge_save_note")).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf(mock, "knowledge_save_note")).toHaveLength(1));
    const note = callsOf(mock, "knowledge_save_note")[0]?.args?.note as Record<string, unknown>;
    expect(note.from_assistant).toBe(true);
    expect(note.conversation_id).toEqual(expect.any(String));
  });
});

describe("knowledge packs on the Data slide", () => {
  it("moves months out only after a second, explicit confirmation", async () => {
    const { mock } = await renderApp(
      {},
      { activeModule: "telegram", slideByModule: { telegram: "data" } },
    );
    await screen.findByTestId("telegram-data");
    await act(async () => {
      await chooseTelegramArchive({ kind: "path", path: "C:\\archive" });
    });
    const panel = await within(slideElement("data")).findByTestId("knowledge-packs", {}, TIMEOUT);
    expect(await within(panel).findAllByTestId("knowledge-pack")).toHaveLength(1);
    const form = within(panel).getByTestId("knowledge-pack-create");
    await userEvent.type(within(form).getByLabelText("Title of the pack"), "Old years");
    await userEvent.type(within(form).getByLabelText("Months before"), "2025-01");
    await userEvent.click(within(form).getByRole("button", { name: "Move out…" }));
    expect(callsOf(mock, "knowledge_pack_move_out")).toHaveLength(0);
    await userEvent.click(
      within(form).getByRole("button", {
        name: "Move everything before 2025-01 out of the archive",
      }),
    );
    await waitFor(() =>
      expect(callsOf(mock, "knowledge_pack_move_out").map((call) => call.args)).toEqual([
        { title: "Old years", chats: [], beforeMonth: "2025-01" },
      ]),
    );
  });
});
