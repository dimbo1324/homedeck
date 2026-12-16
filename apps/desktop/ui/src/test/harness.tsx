import { act, render, screen } from "@testing-library/react";

import { createMockTransport, type MockOptions, type MockTransport } from "@/api/mock";
import { setTransport } from "@/api/transport";
import { App } from "@/app/App";
import { CONSENT_VERSION } from "@/lib/consent";
import { resetAssistantChat } from "@/store/assistant/chat";
import { resetAssistantModels } from "@/store/assistant/models";
import { resetAutostart } from "@/store/autostart";
import { resetDisk } from "@/store/disk";
import { resetEnvironment } from "@/store/environment";
import { resetInventory } from "@/store/inventory";
import { resetAiRun } from "@/store/pack/aiRun";
import { resetArchiveRun } from "@/store/pack/archiveRun";
import { resetSession } from "@/store/pack/session";
import { resetSingleFilePlan } from "@/store/pack/singleFilePlan";
import { resetSingleFile } from "@/store/pack/singleFileRun";
import { resetSterile } from "@/store/pack/sterileRun";
import { DEFAULT_PREFERENCES, type Preferences, usePreferences } from "@/store/preferences";
import { resetKnowledge } from "@/store/knowledge";
import { resetProcessActions } from "@/store/processActions";
import { useShell } from "@/store/shell";
import { resetAllTranscribe } from "@/store/transcribe/busy";
import { resetSystem } from "@/store/system";
import { resetTelegramArchive } from "@/store/telegram/archive";
import { resetTelegramCollector } from "@/store/telegram/collector";
import { resetTelegramData } from "@/store/telegram/data";
import { resetTelegramSearch } from "@/store/telegram/search";
import { resetTelegramUpkeep } from "@/store/telegram/upkeep";
import { useToasts } from "@/store/toasts";
import { useZoom } from "@/store/zoom";

export function resetStores(preferences: Partial<Preferences> = {}): void {
  resetSession();
  resetArchiveRun();
  resetSingleFile();
  resetSingleFilePlan();
  resetSterile();
  resetAiRun();
  resetProcessActions();
  resetSystem();
  resetDisk();
  resetEnvironment();
  resetAutostart();
  resetInventory();
  resetAllTranscribe();
  resetTelegramArchive();
  resetTelegramSearch();
  resetTelegramCollector();
  resetTelegramData();
  resetTelegramUpkeep();
  resetKnowledge();
  resetAssistantChat();
  resetAssistantModels();
  usePreferences.setState({
    ...DEFAULT_PREFERENCES,
    slideByModule: {},
    projects: [],
    ...preferences,
  });
  useShell.setState({ appInfo: null, mapOpen: false, focused: false, dropTarget: null });
  useToasts.setState({ items: [] });
  useZoom.setState({ current: 1, auto: true });
}

export function installMock(options: MockOptions = {}): MockTransport {
  const mock = createMockTransport({ tickMs: 5, ...options });
  setTransport(mock);
  return mock;
}

/** The mounted card of one slide of the module on screen. */
export function slideElement(id: string): HTMLElement {
  const slide = document.querySelector<HTMLElement>(`section[data-slide-id="${id}"]`);
  if (!slide) throw new Error(`slide ${id} is not mounted`);
  return slide;
}

export function callsOf(mock: MockTransport, ...commands: string[]) {
  return mock.calls.filter((call) => commands.includes(call.command));
}

export interface RenderedApp {
  mock: MockTransport;
}

/** Renders the whole app against the mock backend with consent already given, and waits
 * until the workspace is on screen. */
export async function renderApp(
  options: MockOptions = {},
  preferences: Partial<Preferences> = {},
): Promise<RenderedApp> {
  const mock = installMock(options);
  resetStores({ consentVersion: CONSENT_VERSION, seededFromSettings: true, ...preferences });
  render(<App />);
  await screen.findByTestId("dock-position");
  // The element can be found before React has run the effects that attach the window
  // shortcuts; a key fired in that gap goes nowhere and the test fails only under load.
  await act(async () => {});
  return { mock };
}
