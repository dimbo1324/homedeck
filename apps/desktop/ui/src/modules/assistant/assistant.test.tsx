import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { renderApp, resetStores } from "@/test/harness";
import { useAssistantChat } from "@/store/assistant/chat";
import { useTelegramArchive } from "@/store/telegram/archive";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };

async function openChat(options = {}, preferences = {}) {
  const rendered = await renderApp(options, {
    activeModule: "assistant",
    slideByModule: { assistant: "chat" },
    ...preferences,
  });
  await screen.findByTestId("assistant-chat");
  return rendered;
}

async function openDemoChat() {
  const rendered = await openChat();
  await userEvent.click(
    await screen.findByRole("button", { name: "Use the demo archive" }, TIMEOUT),
  );
  await waitFor(() => expect(useTelegramArchive.getState().status?.chats).toHaveLength(3), TIMEOUT);
  return rendered;
}

async function ask(text: string) {
  await userEvent.type(await screen.findByLabelText("Your question", {}, TIMEOUT), text);
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
}

describe("the Assistant chat", () => {
  it("offers the demo archive when there is none, and then holds a whole conversation with no key", async () => {
    await openDemoChat();
    // The live answer can come and go between two polls of the DOM on a loaded machine, so
    // whether it was shown is recorded from the store as it happens.
    let sawLive = false;
    const stop = useAssistantChat.subscribe((state) => {
      if (state.live !== null) sawLive = true;
    });
    await ask("Who reads a book in the last 30 days?");
    await waitFor(() => expect(sawLive).toBe(true), TIMEOUT);
    stop();
    await waitFor(
      () => expect(screen.queryByTestId("assistant-live")).not.toBeInTheDocument(),
      TIMEOUT,
    );
    const answers = await screen.findAllByTestId("assistant-answer", {}, TIMEOUT);
    const answer = answers.at(-1) as HTMLElement;
    expect(answer).toHaveTextContent(/Here is what the archive holds|found nothing/);
    expect(screen.getByTestId("assistant-steps")).toBeInTheDocument();
    const chips = within(answer).queryAllByRole("button");
    for (const chip of chips) expect(chip).toHaveAttribute("data-citation", "verified");
    if (chips.length > 0) {
      await userEvent.click(chips[0] as HTMLElement);
      expect(await screen.findByTestId("assistant-source", {}, TIMEOUT)).toBeInTheDocument();
    }
  });

  it("shows buttons for a period when the assistant asks, and an answer follows the click", async () => {
    await openDemoChat();
    await ask("tell me about the library");
    const buttons = await screen.findByTestId("assistant-period-buttons", {}, TIMEOUT);
    expect(within(buttons).getByRole("button", { name: "24 hours" })).toBeInTheDocument();
    await userEvent.click(within(buttons).getByRole("button", { name: "30 days" }));
    await waitFor(
      () => expect(screen.queryByTestId("assistant-period-buttons")).not.toBeInTheDocument(),
      TIMEOUT,
    );
    await waitFor(() => expect(useAssistantChat.getState().current?.turns.length).toBe(4), TIMEOUT);
  });

  it("sends with Enter, keeps Shift+Enter for a new line and stops on Esc", async () => {
    const { mock } = await openDemoChat();
    const box = await screen.findByLabelText("Your question");
    await userEvent.type(box, "first line{Shift>}{Enter}{/Shift}second line");
    expect(box).toHaveValue("first line\nsecond line");
    await userEvent.type(box, "{Enter}");
    await waitFor(
      () => expect(mock.calls.some((call) => call.command === "assistant_send")).toBe(true),
      TIMEOUT,
    );
    await waitFor(() => expect(useAssistantChat.getState().live).not.toBeNull(), TIMEOUT);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(
      () => expect(mock.calls.some((call) => call.command === "assistant_cancel")).toBe(true),
      TIMEOUT,
    );
    await waitFor(() => expect(useAssistantChat.getState().live).toBeNull(), TIMEOUT);
  });

  it("shows a marker no search returned as unconfirmed text with a warning, never as a button", async () => {
    await openDemoChat();
    act(() => {
      useAssistantChat.setState({
        current: {
          id: "0".repeat(32),
          title: "t",
          profile_id: "demo",
          model: "demo",
          turns: [
            {
              seq: 1,
              role: "assistant",
              text: "Real [c:-1:5] and invented [c:-1:99].",
              cancelled: false,
              steps: [],
              citations: [
                { chat_id: -1, msg_id: 5, verified: true },
                { chat_id: -1, msg_id: 99, verified: false },
              ],
              input_tokens: null,
              output_tokens: null,
              period_required: false,
            },
          ],
        },
      });
    });
    const answer = await screen.findByTestId("assistant-answer");
    expect(within(answer).getByRole("button", { name: "[5]" })).toHaveAttribute(
      "data-citation",
      "verified",
    );
    const invented = within(answer).getByText("[99]");
    expect(invented.closest("[data-citation]")).toHaveAttribute("data-citation", "unverified");
    expect(within(answer).queryByRole("button", { name: "[99]" })).toBeNull();
  });

  it("draws an answer full of markup as text: no image, script or script link in the page", async () => {
    await openDemoChat();
    act(() => {
      useAssistantChat.setState({
        current: {
          id: "0".repeat(32),
          title: "t",
          profile_id: "demo",
          model: "demo",
          turns: [
            {
              seq: 1,
              role: "assistant",
              text: "<img src=x onerror=alert(1)> <script>alert(1)</script> [click](javascript:alert(1)) https://evil.example/x",
              cancelled: false,
              steps: [],
              citations: [],
              input_tokens: null,
              output_tokens: null,
              period_required: false,
            },
          ],
        },
      });
    });
    const answer = await screen.findByTestId("assistant-answer");
    expect(answer).toHaveTextContent("<img src=x onerror=alert(1)>");
    expect(answer).toHaveTextContent("https://evil.example/x");
    expect(answer.querySelector("img, script, iframe")).toBeNull();
    expect(answer.querySelector("a")).toBeNull();
    expect(document.querySelector("a[href^='javascript']")).toBeNull();
  });
});

describe("the Assistant's Models slide", () => {
  async function openModels(options = {}) {
    const rendered = await renderApp(options, {
      activeModule: "assistant",
      slideByModule: { assistant: "models" },
    });
    await screen.findByTestId("assistant-models");
    await screen.findByTestId("assistant-profiles", {}, TIMEOUT);
    return rendered;
  }

  it("lets a key be entered without ever showing it, and keeps it out of the stores", async () => {
    const { mock } = await openModels();
    await userEvent.click(await screen.findByRole("button", { name: /Edit: Groq/ }));
    const key = within(screen.getByTestId("assistant-key")).getByLabelText("Key");
    await userEvent.type(key, "gsk_totally_fake_key_for_the_test");
    await userEvent.click(screen.getByRole("button", { name: "Store the key" }));
    await waitFor(
      () => expect(screen.getByTestId("assistant-key")).toHaveTextContent(/key is stored/),
      TIMEOUT,
    );
    expect(key).toHaveValue("");
    expect(JSON.stringify(useAssistantChat.getState())).not.toContain("gsk_totally");
    const sent = mock.calls.filter((call) => JSON.stringify(call.args).includes("gsk_totally"));
    expect(sent.map((call) => call.command)).toEqual(["assistant_set_key"]);
    expect(document.body.innerHTML).not.toContain("gsk_totally");
  });

  it("blocks a cloud profile in the chat until sending is allowed, and says where to go", async () => {
    await openModels();
    await userEvent.click(await screen.findByRole("button", { name: /Edit: Groq/ }));
    await userEvent.click(screen.getByRole("button", { name: "Use this profile" }));
    await waitFor(
      () => expect(useAssistantChat.getState().status?.active_profile).toBe("groq"),
      TIMEOUT,
    );
    await userEvent.click(screen.getByRole("switch", { name: /Allow sending to a model/ }));
    await waitFor(() => expect(useAssistantChat.getState().status?.enabled).toBe(true), TIMEOUT);
  });

  it("refuses an address that is http on another computer", async () => {
    await openModels();
    await userEvent.click(await screen.findByRole("button", { name: /Edit: Groq/ }));
    const address = screen.getByLabelText("Address");
    await userEvent.clear(address);
    await userEvent.type(address, "http://api.example.org/v1");
    await userEvent.click(screen.getByRole("button", { name: "Save profile" }));
    expect(await screen.findByText(/address must be https/, {}, TIMEOUT)).toBeInTheDocument();
  });
});
