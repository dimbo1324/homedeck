import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { CONSENT_VERSION } from "@/lib/consent";
import { usePreferences } from "@/store/preferences";
import { installMock, renderApp, resetStores } from "@/test/harness";

import { App } from "./App";

beforeEach(() => resetStores());

describe("consent gate", () => {
  it("blocks the workspace until accepted, then remembers the version", async () => {
    installMock();
    render(<App />);
    expect(await screen.findByRole("dialog", { name: "Before you start" })).toBeInTheDocument();
    expect(screen.queryByTestId("dock-position")).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "I agree and want to use homedeck" }));
    expect(await screen.findByTestId("dock-position")).toBeInTheDocument();
    expect(usePreferences.getState().consentVersion).toBe(CONSENT_VERSION);
  });

  it("shows again when the accepted version is older", async () => {
    installMock();
    resetStores({ consentVersion: CONSENT_VERSION - 1 });
    render(<App />);
    expect(await screen.findByRole("dialog", { name: "Before you start" })).toBeInTheDocument();
  });

  it("asks again everyone who accepted version 2, and says what homedeck now does", async () => {
    installMock();
    resetStores({ consentVersion: 2 });
    render(<App />);
    const dialog = await screen.findByRole("dialog", { name: "Before you start" });
    expect(CONSENT_VERSION).toBe(5);
    expect(dialog).toHaveTextContent(
      /Only when you ask and confirm, it can lower a process's priority, suspend it/,
    );
    expect(dialog).toHaveTextContent(/switch one of your own entries off or on/);
    expect(dialog).toHaveTextContent(/Inventory module reads a great deal/);
    expect(dialog).toHaveTextContent(/separate SECRETS folder/);
    expect(dialog).toHaveTextContent(
      /never asks for administrator rights and never uses the network/,
    );
    expect(dialog).toHaveTextContent(/keeps running in the system tray/);
    expect(dialog).toHaveTextContent(/former name, codepack/);
  });

  it("asks again everyone who accepted version 3, and names Transcription's network use", async () => {
    installMock();
    resetStores({ consentVersion: 3 });
    render(<App />);
    const dialog = await screen.findByRole("dialog", { name: "Before you start" });
    expect(dialog).toHaveTextContent(/Transcription module turns recordings you choose into text/);
    expect(dialog).toHaveTextContent(/asks GitHub and Hugging Face for a newer speech engine/);
  });

  it("asks again everyone who accepted version 4, and says what the Assistant sends", async () => {
    installMock();
    resetStores({ consentVersion: 4 });
    render(<App />);
    const dialog = await screen.findByRole("dialog", { name: "Before you start" });
    expect(CONSENT_VERSION).toBe(5);
    expect(dialog).toHaveTextContent(/Assistant module answers questions about a Telegram archive/);
    expect(dialog).toHaveTextContent(/without the names of senders, with secrets, phone numbers/);
    expect(dialog).toHaveTextContent(/send nothing anywhere/);
  });

  it("does not ask again once version 5 was accepted", async () => {
    installMock();
    resetStores({ consentVersion: 5, seededFromSettings: true });
    render(<App />);
    expect(await screen.findByTestId("dock-position")).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Before you start" })).not.toBeInTheDocument();
  });

  it("explains that quitting needs the tab closed in the browser preview", async () => {
    installMock();
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Quit" }));
    expect(await screen.findByText(/close the tab/)).toBeInTheDocument();
  });

  it("switches its own language", async () => {
    installMock();
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "RU" }));
    expect(
      screen.getByRole("button", { name: "Я согласен и хочу пользоваться homedeck" }),
    ).toBeInTheDocument();
  });
});

describe("modules", () => {
  it("switching modules changes data-module and remembers each module's slide", async () => {
    await renderApp();
    expect(document.documentElement.dataset.module).toBe("pack");

    await userEvent.click(screen.getByRole("button", { name: /^05 · Export/ }));
    expect(screen.getByTestId("dock-position")).toHaveTextContent("05");

    await userEvent.click(screen.getByTestId("module-system"));
    expect(document.documentElement.dataset.module).toBe("system");
    expect(document.documentElement.style.getPropertyValue("--module-hue")).toBe("236");
    expect(screen.getByTestId("dock-position")).toHaveTextContent("01");

    await userEvent.click(screen.getByRole("button", { name: /^03 · Ports/ }));
    fireEvent.keyDown(window, { key: "1", code: "Digit1", altKey: true });
    expect(document.documentElement.dataset.module).toBe("pack");
    expect(screen.getByTestId("dock-position")).toHaveTextContent("05");

    fireEvent.keyDown(window, { key: "2", code: "Digit2", altKey: true });
    expect(screen.getByTestId("dock-position")).toHaveTextContent("03");
  });

  it("moves between slides with arrows and digits, wrapping around", async () => {
    await renderApp();
    fireEvent.keyDown(window, { key: "ArrowLeft", code: "ArrowLeft" });
    expect(screen.getByTestId("dock-position")).toHaveTextContent("09");
    fireEvent.keyDown(window, { key: "ArrowRight", code: "ArrowRight" });
    expect(screen.getByTestId("dock-position")).toHaveTextContent("01");
    fireEvent.keyDown(window, { key: "3", code: "Digit3" });
    expect(screen.getByTestId("dock-position")).toHaveTextContent("03");
  });

  it("opens the map with M and jumps to a slide from it", async () => {
    await renderApp();
    fireEvent.keyDown(window, { key: "m", code: "KeyM" });
    const map = await screen.findByRole("dialog", { name: "Map" });
    expect(within(map).getByText("Modules")).toBeInTheDocument();
    await userEvent.click(within(map).getByRole("button", { name: /History/ }));
    expect(screen.queryByRole("dialog", { name: "Map" })).not.toBeInTheDocument();
    expect(screen.getByTestId("dock-position")).toHaveTextContent("08");
  });

  it("hides the chrome in focus mode and restores it with Escape", async () => {
    await renderApp();
    fireEvent.keyDown(window, { key: "f", code: "KeyF" });
    expect(screen.queryByTestId("dock-position")).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    expect(screen.getByTestId("dock-position")).toBeInTheDocument();
  });
});

describe("appearance", () => {
  it("keeps the dark logo and swaps data-theme with the theme toggle", async () => {
    await renderApp({}, { theme: "dark" });
    expect(screen.getByTestId("brand-logo")).toHaveAttribute("src", "/brand/logo-dark.png");
    expect(document.documentElement.dataset.theme).toBe("dark");

    await userEvent.click(screen.getByRole("radio", { name: "Light" }));
    expect(screen.getByTestId("brand-logo")).toHaveAttribute("src", "/brand/logo-dark.png");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(usePreferences.getState().theme).toBe("light");
  });

  it("switches the interface language without a restart", async () => {
    await renderApp();
    await userEvent.click(screen.getByRole("button", { name: "Switch to Russian" }));
    expect(screen.getByTestId("module-pack")).toHaveTextContent("Упаковка");
    expect(document.documentElement.lang).toBe("ru");
  });
});

describe("project", () => {
  it("opens a dropped folder and lands on Settings", async () => {
    const { mock } = await renderApp();
    await waitFor(() =>
      expect(mock.calls.some((call) => call.command === "get_app_info")).toBe(true),
    );
    await waitFor(() => mock.dragDrop("drop", ["C:\\code\\dropped"]));
    await waitFor(() => expect(screen.getByTestId("dock-position")).toHaveTextContent("02"));
    expect(mock.calls.find((call) => call.command === "open_project")?.args.path).toBe(
      "C:\\code\\dropped",
    );
  });
});
