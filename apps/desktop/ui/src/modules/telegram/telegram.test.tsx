import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { MOCK_PROJECT } from "@/api/mock/fixtures";
import type { KnowledgeHit, KnowledgePage } from "@/api/types";
import { chooseTelegramArchive, useTelegramArchive } from "@/store/telegram/archive";
import { callsOf, renderApp, resetStores, slideElement } from "@/test/harness";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };

const MARKER: Record<string, string> = {
  overview: "telegram-overview",
  search: "telegram-search",
  data: "telegram-data",
  settings: "telegram-settings",
};

async function openModule(slide: string, options = {}, preferences = {}) {
  const rendered = await renderApp(options, {
    activeModule: "telegram",
    slideByModule: { telegram: slide },
    ...preferences,
  });
  await screen.findByTestId(MARKER[slide] as string);
  return rendered;
}

async function openDemo(slide: string, options = {}, preferences = {}) {
  const rendered = await openModule(slide, options, preferences);
  await act(async () => {
    await chooseTelegramArchive({ kind: "demo" });
  });
  await waitFor(() => expect(useTelegramArchive.getState().status?.chats).toHaveLength(3), TIMEOUT);
  await screen.findByTestId(MARKER[slide] as string);
  return rendered;
}

const fakeHit = (text: string, id: number): KnowledgeHit => ({
  chat_id: -1,
  chat_title: "Chat",
  msg_id: id,
  date: 1_790_000_000,
  text,
  edited: false,
  deleted: false,
  reply_to: null,
  media_type: null,
  link: null,
});

const fakePage = (
  hits: KnowledgeHit[],
  state: KnowledgePage["index"]["state"] = "ready",
): KnowledgePage => ({
  hits,
  total: hits.length,
  total_is_exact: true,
  searched_only_newest: null,
  periods: [],
  index: { state, indexed: 40, total: 100, postponed: 0, error_code: null },
});

const messageTexts = () =>
  screen.queryAllByTestId("telegram-message-text").map((element) => element.textContent);

const box = () => screen.getByRole("searchbox", { name: "Search the archive" });

async function search(text: string) {
  await userEvent.clear(box());
  await userEvent.type(box(), text);
}

describe("Overview", () => {
  it("offers the demo and a folder when there is no archive, and nothing that does not work", async () => {
    await openModule("overview");
    const section = slideElement("overview");
    expect(await within(section).findByText("No archive yet")).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: "Open the demo" })).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: "Choose a folder…" })).toBeInTheDocument();
    expect(within(section).getByText("Sign in to Telegram")).toBeInTheDocument();
    const text = section.textContent ?? "";
    for (const word of ["coming soon", "Assistant", "Notes", "Duplicates"]) {
      expect(text.toLowerCase()).not.toContain(word.toLowerCase());
    }
  });

  it("opens the demo: its chats, records, dates with seconds and a zone, and the index", async () => {
    const { mock } = await openModule("overview");
    const section = slideElement("overview");
    await userEvent.click(await within(section).findByRole("button", { name: "Open the demo" }));
    await within(section).findAllByTestId("telegram-chat", {}, TIMEOUT);
    expect(callsOf(mock, "telegram_set_archive")[0]?.args).toEqual({ choice: { kind: "demo" } });
    expect(
      within(section).getByText(/demo archive: three chats of invented messages/),
    ).toBeInTheDocument();
    const rows = within(section).getAllByTestId("telegram-chat");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("Demo: Club de ajedrez");
    expect(rows[0]?.textContent).toMatch(/\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \S+/);
    await within(section).findByText(/Search index ready/, {}, TIMEOUT);
  });

  it("opens a folder the person picked, as a real archive", async () => {
    const { mock } = await openModule("overview");
    const section = slideElement("overview");
    await userEvent.click(await within(section).findByRole("button", { name: "Choose a folder…" }));
    await within(section).findAllByTestId("telegram-chat", {}, TIMEOUT);
    expect(callsOf(mock, "telegram_set_archive")[0]?.args).toEqual({
      choice: { kind: "path", path: MOCK_PROJECT },
    });
    expect(within(section).queryByText(/demo archive: three chats/)).toBeNull();
    expect(within(section).getByText("A folder you chose")).toBeInTheDocument();
  });

  it("says plainly when the archive cannot be read", async () => {
    await renderApp(
      {
        overrides: {
          telegram_archive_status: () => {
            throw { message: "boom", code: "telegram_settings_unreadable" };
          },
        },
      },
      { activeModule: "telegram", slideByModule: { telegram: "overview" } },
    );
    expect(
      await screen.findByText(/The archive cannot be read\./, {}, TIMEOUT),
    ).toBeInTheDocument();
    expect(screen.getByText(/Telegram settings file is damaged/)).toBeInTheDocument();
  });

  it("warns about a OneDrive folder", async () => {
    await openModule("overview");
    await act(async () => {
      await chooseTelegramArchive({ kind: "demo" });
    });
    act(() => {
      const status = useTelegramArchive.getState().status;
      if (status) useTelegramArchive.setState({ status: { ...status, cloud_synced: true } });
    });
    expect(await screen.findByText(/synced by OneDrive/, {}, TIMEOUT)).toBeInTheDocument();
  });
});

describe("Search", () => {
  it("sends nothing and says so when there is no archive", async () => {
    const { mock } = await renderApp(
      {},
      { activeModule: "telegram", slideByModule: { telegram: "search" } },
    );
    expect(
      await screen.findByText("There is no archive to search", {}, TIMEOUT),
    ).toBeInTheDocument();
    expect(callsOf(mock, "knowledge_search")).toHaveLength(0);
  });

  it("waits for a pause in typing and then sends one search", async () => {
    const { mock } = await openDemo("search");
    await screen.findByTestId("telegram-search");
    await search("trail");
    await waitFor(() => expect(callsOf(mock, "knowledge_search")).toHaveLength(1), TIMEOUT);
    expect(callsOf(mock, "knowledge_search")[0]?.args).toMatchObject({
      query: "trail",
      sort: "newest",
      limit: 50,
      offset: 0,
    });
  });

  it("shows results as plain text with the searched word marked, and no links for the demo", async () => {
    await openDemo("search");
    await screen.findByTestId("telegram-search");
    await search("trail");
    const list = await screen.findByRole("list", { name: "Search results" }, TIMEOUT);
    const rows = within(list).getAllByTestId("telegram-result");
    expect(rows.length).toBeGreaterThan(0);
    const marks = list.querySelectorAll("mark");
    expect(marks.length).toBeGreaterThan(0);
    for (const mark of marks) expect(mark.textContent?.toLowerCase()).toBe("trail");
    expect(rows[0]?.textContent).toMatch(/\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \S+/);
    expect(screen.queryByRole("button", { name: "Open in Telegram" })).toBeNull();
    expect(screen.getByText(/demo's messages are not in Telegram/)).toBeInTheDocument();
    expect(screen.getByTestId("telegram-summary")).toHaveTextContent(/\d+ found/);
  });

  it("narrows by the link filter and by a period, and shows the period used", async () => {
    const { mock } = await openDemo("search");
    await screen.findByTestId("telegram-search");
    await userEvent.click(screen.getByRole("button", { name: "Links" }));
    await userEvent.selectOptions(screen.getByLabelText("Period"), "last week");
    await waitFor(() => {
      const last = callsOf(mock, "knowledge_search").at(-1)?.args as {
        filters?: Record<string, unknown>;
      };
      expect(last?.filters).toMatchObject({ links: true, period: "last week" });
    }, TIMEOUT);
    const list = await screen.findByRole("list", { name: "Search results" }, TIMEOUT);
    for (const row of within(list).getAllByTestId("telegram-result")) {
      expect(row.textContent).toContain("https://");
    }
    expect(screen.getByText(/Period: last week/)).toBeInTheDocument();
  });

  it("restricts to one chat and sorts oldest first", async () => {
    const { mock } = await openDemo("search");
    await screen.findByTestId("telegram-search");
    await userEvent.selectOptions(screen.getByLabelText("Chat"), "Demo: Club de ajedrez");
    await userEvent.selectOptions(screen.getByLabelText("Sort"), "oldest");
    await waitFor(() => {
      const last = callsOf(mock, "knowledge_search").at(-1)?.args as {
        filters?: { chat?: string };
        sort?: string;
      };
      expect(last?.filters?.chat).toBe("-1001999000002");
      expect(last?.sort).toBe("oldest");
    }, TIMEOUT);
    const list = await screen.findByRole("list", { name: "Search results" }, TIMEOUT);
    for (const row of within(list).getAllByTestId("telegram-result")) {
      expect(row).toHaveTextContent("Club de ajedrez");
    }
  });

  it("explains a custom period that is not understood and sends no search for it", async () => {
    const { mock } = await openDemo("search");
    await screen.findByTestId("telegram-search");
    await userEvent.selectOptions(screen.getByLabelText("Period"), "custom");
    await userEvent.type(screen.getByLabelText("A period in words or dates"), "sometime soon");
    expect(
      await screen.findByText(/This period is not understood/, {}, TIMEOUT),
    ).toBeInTheDocument();
    await search("trail");
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 400));
    });
    expect(callsOf(mock, "knowledge_search")).toHaveLength(0);
  });

  it("shows a mistake in the query under the box, with its position", async () => {
    await openDemo("search");
    await screen.findByTestId("telegram-search");
    await search('"bank');
    const alert = await screen.findByRole("alert", {}, TIMEOUT);
    expect(alert).toHaveTextContent("The query cannot be understood");
    expect(alert).toHaveTextContent("at character 1");
    expect(box()).toHaveAttribute("aria-invalid", "true");
    expect(screen.queryByTestId("telegram-result")).toBeNull();
  });

  it("ignores the answer to a search that is no longer the latest", async () => {
    const pending: Array<(page: KnowledgePage) => void> = [];
    await openDemo("search", {
      overrides: {
        knowledge_search: () =>
          new Promise<KnowledgePage>((resolve) => {
            pending.push(resolve);
          }),
      },
    });
    await search("old");
    await waitFor(() => expect(pending).toHaveLength(1), TIMEOUT);
    await search("new");
    await waitFor(() => expect(pending).toHaveLength(2), TIMEOUT);
    await act(async () => {
      pending[1]?.(fakePage([fakeHit("the NEWER answer", 2)]));
    });
    await waitFor(() => expect(messageTexts()).toEqual(["the NEWER answer"]), TIMEOUT);
    await act(async () => {
      pending[0]?.(fakePage([fakeHit("the OLDER answer", 1)]));
    });
    expect(messageTexts()).toEqual(["the NEWER answer"]);
  });

  it("says the results are incomplete while the index is being built", async () => {
    await openDemo("search", {
      overrides: {
        knowledge_search: () => fakePage([fakeHit("a message already indexed", 1)], "building"),
      },
    });
    await search("message");
    expect(await screen.findByText(/results are incomplete/, {}, TIMEOUT)).toBeInTheDocument();
    expect(screen.getByText(/being built: 40 of about 100/, { exact: false })).toBeInTheDocument();
    expect(messageTexts()).toEqual(["a message already indexed"]);
  });

  it("notes that a short text is looked for in the newest messages only", async () => {
    await openDemo("search", {
      overrides: {
        knowledge_search: () => ({
          ...fakePage([fakeHit("hi there", 1)]),
          searched_only_newest: 20_000,
        }),
      },
    });
    await search("hi");
    expect(
      await screen.findByText(/one or two letters is looked for in the newest 20,000/, {}, TIMEOUT),
    ).toBeInTheDocument();
  });

  it("says nothing was found, and what to try", async () => {
    await openDemo("search");
    await search("zzzzqqqq");
    expect(await screen.findByText("Nothing found", {}, TIMEOUT)).toBeInTheDocument();
  });

  it("says the index is not available instead of showing nothing", async () => {
    await openDemo("search", {
      overrides: {
        knowledge_search: () => {
          throw { code: "index_unavailable", message: "no index" };
        },
      },
    });
    await search("trail");
    expect(
      await screen.findByText(/search index is not available yet/, {}, TIMEOUT),
    ).toBeInTheDocument();
  });

  it("opens the messages around a result, with the result marked", async () => {
    await openDemo("search");
    await screen.findByTestId("telegram-search");
    await search("trail");
    const list = await screen.findByRole("list", { name: "Search results" }, TIMEOUT);
    await userEvent.click(
      within(list).getAllByRole("button", {
        name: "Show the messages around it",
      })[0] as HTMLElement,
    );
    const context = await screen.findByTestId("telegram-context", {}, TIMEOUT);
    await waitFor(
      () => expect(context.querySelectorAll("li").length).toBeGreaterThanOrEqual(4),
      TIMEOUT,
    );
    expect(context.querySelectorAll("li[data-target='true']")).toHaveLength(1);
    await userEvent.click(screen.getByRole("button", { name: "Close the context" }));
    expect(screen.queryByTestId("telegram-context")).toBeNull();
  });

  it("opens a message in Telegram and copies its link, for an archive that is not the demo", async () => {
    const { mock } = await openModule("search");
    await act(async () => {
      await chooseTelegramArchive({ kind: "path", path: MOCK_PROJECT });
    });
    await waitFor(
      () => expect(useTelegramArchive.getState().status?.chats).toHaveLength(3),
      TIMEOUT,
    );
    await search("trail");
    const open = (
      await screen.findAllByRole("button", { name: "Open in Telegram" }, TIMEOUT)
    )[0] as HTMLElement;
    await userEvent.click(open);
    await waitFor(() => expect(callsOf(mock, "open_telegram_link")).toHaveLength(1), TIMEOUT);
    expect(callsOf(mock, "open_telegram_link")[0]?.args).toMatchObject({
      url: expect.stringMatching(/^https:\/\/t\.me\/c\/\d+\/\d+$/),
    });
    expect(screen.getAllByRole("button", { name: "Copy the link" }).length).toBeGreaterThan(0);
  });

  it("shows a message that looks like markup as the text it is", async () => {
    const hostile =
      '<img src=x onerror=alert(1)> <script>alert(2)</script> **bold** [click](javascript:alert(3)) <a href="javascript:alert(4)">x</a>';
    await openDemo("search", {
      overrides: { knowledge_search: () => fakePage([fakeHit(hostile, 1)]) },
    });
    await search("x");
    const text = await screen.findByTestId("telegram-message-text", {}, TIMEOUT);
    expect(text.textContent).toBe(hostile);
    const slide = slideElement("search");
    expect(slide.querySelector("img")).toBeNull();
    expect(slide.querySelector("script")).toBeNull();
    expect(slide.querySelector("a")).toBeNull();
    expect(slide.querySelector("[onerror]")).toBeNull();
  });

  it("focuses the search box on Ctrl+F", async () => {
    await openDemo("search");
    await screen.findByTestId("telegram-search");
    fireEvent.keyDown(window, { code: "KeyF", key: "f", ctrlKey: true });
    expect(box()).toHaveFocus();
  });
});

describe("Data", () => {
  it("lists the chats with their dates and why older messages are missing", async () => {
    await openDemo("data");
    const section = slideElement("data");
    const rows = await within(section).findAllByTestId("telegram-data-chat", {}, TIMEOUT);
    expect(rows).toHaveLength(3);
    expect(
      within(section)
        .getAllByTestId("telegram-floor")
        .map((cell) => cell.textContent),
    ).toContain("trimmed by hand (50%)");
  });

  it("runs the read-only check and shows what it found", async () => {
    const { mock } = await openDemo("data");
    const section = slideElement("data");
    await userEvent.click(within(section).getByRole("button", { name: "Run the check" }));
    const result = await within(section).findByTestId("telegram-check", {}, TIMEOUT);
    await waitFor(() => expect(result).toHaveTextContent("1 finding(s)"), TIMEOUT);
    expect(result).toHaveTextContent("oldest messages were trimmed");
    expect(callsOf(mock, "telegram_check")).toHaveLength(1);
  });

  it("exports one chat without names unless asked, and shows where the file is", async () => {
    const { mock } = await openDemo("data");
    const section = slideElement("data");
    const names = within(section).getByRole("switch", { name: /Include sender names/ });
    expect(names).toHaveAttribute("aria-checked", "false");
    await userEvent.click(within(section).getByRole("button", { name: "Export" }));
    await within(section).findByText(/Written: /, {}, TIMEOUT);
    expect(callsOf(mock, "telegram_export_json")[0]?.args).toMatchObject({ names: false });
    await userEvent.click(names);
    await userEvent.click(within(section).getByRole("button", { name: "Export" }));
    await waitFor(() => expect(callsOf(mock, "telegram_export_json")).toHaveLength(2), TIMEOUT);
    expect(callsOf(mock, "telegram_export_json")[1]?.args).toMatchObject({ names: true });
  });

  it("rebuilds the index on request", async () => {
    const { mock } = await openDemo("data");
    const section = slideElement("data");
    await userEvent.click(within(section).getByRole("button", { name: "Rebuild the index" }));
    await waitFor(() => expect(callsOf(mock, "knowledge_rebuild_index")).toHaveLength(1), TIMEOUT);
  });

  it("reports a failed export in words, with no file shown", async () => {
    await openDemo("data", {
      overrides: {
        telegram_export_json: () => {
          throw { message: "busy", code: "archive_locked" };
        },
      },
    });
    const section = slideElement("data");
    await userEvent.click(within(section).getByRole("button", { name: "Export" }));
    expect(
      await screen.findByText(/Another homedeck process is writing/, {}, TIMEOUT),
    ).toBeInTheDocument();
    expect(within(section).queryByText(/Written: /)).toBeNull();
  });
});

describe("Settings", () => {
  it("shows the folder and goes back to the default place", async () => {
    const { mock } = await openDemo("settings");
    const section = slideElement("settings");
    await waitFor(
      () =>
        expect(within(section).getByTestId("path-Archive folder")).toHaveTextContent(
          "demo-archive",
        ),
      TIMEOUT,
    );
    await userEvent.click(within(section).getByRole("button", { name: "Use the default place" }));
    await waitFor(() => {
      expect(callsOf(mock, "telegram_set_archive").at(-1)?.args).toEqual({
        choice: { kind: "default" },
      });
    }, TIMEOUT);
    await waitFor(
      () =>
        expect(within(section).getByTestId("path-Archive folder")).toHaveTextContent("ChatImport"),
      TIMEOUT,
    );
  });

  it("offers the folder and the account's keys, and never shows a stored hash", async () => {
    await openModule("settings");
    const section = slideElement("settings");
    expect(await within(section).findByText("Telegram account")).toBeInTheDocument();
    const switches = within(section).queryAllByRole("switch");
    expect(switches.map((item) => item.closest("div")?.textContent)).toEqual([
      expect.stringContaining("Download media"),
    ]);
    const hash = within(section).getByLabelText("api_hash");
    expect(hash).toHaveAttribute("type", "password");
    expect(hash).toHaveValue("");
  });
});

describe("the Guide key and the module's place", () => {
  it("opens the Guide with F1", async () => {
    await openModule("overview");
    fireEvent.keyDown(window, { code: "F1", key: "F1" });
    await waitFor(() => expect(document.documentElement.dataset.module).toBe("guide"));
  });
});

describe("Russian", () => {
  it("shows the empty state, the search and the dates in Russian", async () => {
    await openModule("overview", {}, { language: "ru" });
    const section = slideElement("overview");
    expect(await within(section).findByText("Архива пока нет")).toBeInTheDocument();
    await userEvent.click(within(section).getByRole("button", { name: "Открыть демо" }));
    await within(section).findAllByTestId("telegram-chat", {}, TIMEOUT);
    expect(within(section).getByText(/Это демо-архив/)).toBeInTheDocument();
    expect(within(section).getAllByTestId("telegram-chat")[0]?.textContent).toMatch(
      /\d{2}\.\d{2}\.\d{4}|\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}/,
    );
  });
});
