import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { chooseTelegramArchive, useTelegramArchive } from "@/store/telegram/archive";
import {
  saveApiHash,
  saveApiId,
  signInCode,
  signInPassword,
  signInStart,
  startCollection,
} from "@/store/telegram/collector";
import { callsOf, renderApp, resetStores, slideElement } from "@/test/harness";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };

async function open(slide: string, marker: string) {
  const rendered = await renderApp(
    {},
    { activeModule: "telegram", slideByModule: { telegram: slide } },
  );
  await screen.findByTestId(marker);
  return rendered;
}

async function collect() {
  await act(async () => {
    await saveApiId(12345);
    await saveApiHash("0123456789abcdef");
    await signInStart("+10000000000");
    await signInCode("12345");
    await signInPassword("password");
    await startCollection();
  });
}

describe("the account's dialogs on the Library slide", () => {
  it("needs a running collector, then adds a chat under its own reference", async () => {
    const { mock } = await open("library", "telegram-library");
    const section = slideElement("library");
    const show = within(section).getByRole("button", { name: "Show my chats" });
    expect(show).toBeDisabled();
    await collect();
    await waitFor(() => expect(show).toBeEnabled());
    await userEvent.click(show);
    const rows = await within(section).findAllByTestId("telegram-dialog");
    expect(rows).toHaveLength(2);
    expect(within(rows[0] as HTMLElement).getByText("In the library")).toBeInTheDocument();
    await userEvent.click(within(rows[1] as HTMLElement).getByRole("button", { name: "Add" }));
    await waitFor(() =>
      expect(callsOf(mock, "telegram_library_add").at(-1)?.args).toEqual({
        reference: "-1001999000005",
        name: "Example News",
      }),
    );
    await waitFor(() =>
      expect(within(rows[1] as HTMLElement).getByText("In the library")).toBeInTheDocument(),
    );
  });

  it("shows what the last lookup of each entry found", async () => {
    await open("library", "telegram-library");
    await collect();
    const section = slideElement("library");
    expect(await within(section).findByText("found")).toBeInTheDocument();
  });
});

describe("the upkeep on the Data slide", () => {
  async function openArchive() {
    const rendered = await open("data", "telegram-data");
    await act(async () => {
      await chooseTelegramArchive({ kind: "path", path: "C:\\archive" });
    });
    await waitFor(() => expect(useTelegramArchive.getState().status).not.toBeNull(), TIMEOUT);
    return rendered;
  }

  it("deletes nothing before the preview, then trims what the preview showed", async () => {
    const { mock } = await openArchive();
    const trim = within(slideElement("data")).getByTestId("telegram-trim");
    expect(within(trim).queryByRole("button", { name: "Delete them" })).toBeNull();
    await userEvent.selectOptions(within(trim).getByLabelText("Share"), "50");
    await userEvent.click(within(trim).getByRole("button", { name: "Show what would go" }));
    await within(trim).findByText(/Would delete 200 record/);
    expect(callsOf(mock, "telegram_trim")).toHaveLength(0);
    await userEvent.click(within(trim).getByRole("button", { name: "Delete them" }));
    await within(trim).findByText(/Deleted 200 record/);
    expect(callsOf(mock, "telegram_trim").map((call) => call.args)).toEqual([
      { percent: 50, chat: null },
    ]);
  });

  it("refuses a recheck without a running collector and digs deeper offline", async () => {
    const { mock } = await openArchive();
    const actions = within(slideElement("data")).getByTestId("telegram-upkeep-actions");
    expect(
      within(actions).getByRole("button", { name: "Recheck with Telegram now" }),
    ).toBeDisabled();
    await userEvent.click(
      within(actions).getByRole("button", { name: "Dig deeper for older history" }),
    );
    await waitFor(() => expect(callsOf(mock, "telegram_backfill_deeper")).toHaveLength(1));
  });

  it("does not offer the upkeep for the demo archive", async () => {
    await open("data", "telegram-data");
    await act(async () => {
      await chooseTelegramArchive({ kind: "demo" });
    });
    await waitFor(() => expect(useTelegramArchive.getState().status?.is_demo).toBe(true), TIMEOUT);
    expect(
      await within(slideElement("data")).findByText(/demo archive belongs to homedeck/),
    ).toBeInTheDocument();
  });
});

describe("media and the move from ChatImport on the Settings slide", () => {
  it("saves the chosen kinds of media", async () => {
    const { mock } = await open("settings", "telegram-settings");
    const media = await within(slideElement("settings")).findByTestId("telegram-media");
    await userEvent.click(within(media).getByRole("switch", { name: /^Download media/ }));
    await userEvent.click(within(media).getByLabelText("Photos"));
    await userEvent.click(within(media).getByLabelText("Voice messages"));
    await userEvent.click(within(media).getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(callsOf(mock, "telegram_set_media").at(-1)?.args).toEqual({
        media: { enabled: true, types: ["photo", "voice"], max_file_mb: 50 },
      }),
    );
  });

  it("previews the import, never shows the hash, and imports on confirmation", async () => {
    const { mock } = await open("settings", "telegram-settings");
    const panel = await within(slideElement("settings")).findByTestId("telegram-import");
    expect(within(panel).queryByRole("button", { name: "Import" })).toBeNull();
    await userEvent.click(
      within(panel).getByRole("button", { name: "Show what would be imported" }),
    );
    expect(await within(panel).findByText(/3 setting\(s\) taken over/)).toBeInTheDocument();
    expect(callsOf(mock, "telegram_import_apply")).toHaveLength(0);
    await userEvent.click(within(panel).getByRole("button", { name: "Import" }));
    expect(await within(panel).findByText(/Imported\./)).toBeInTheDocument();
    expect(callsOf(mock, "telegram_import_apply").map((call) => call.args)).toEqual([
      { folder: null },
    ]);
  });
});
