// Smoke tests against the real window. Read-only by construction: nothing here clicks a
// process action, and no project is opened (the folder picker is a native dialog that
// WebDriver cannot reach; a drop is an OS drag event it cannot send).
import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";

import { SECRET_VALUE, SECRET_VARIABLE } from "../lib/environment.mjs";
import {
  acceptConsentIfShown,
  activeModule,
  closeApp,
  openApp,
  pressAlt,
  pressDigit,
  screenshotOnFailure,
  waitForModule,
  waitForRows,
  waitForSlide,
} from "../lib/session.mjs";

const MODULE_IDS = [
  "pack",
  "system",
  "disk",
  "environment",
  "autostart",
  "inventory",
  "transcribe",
  "telegram",
  "assistant",
  "guide",
];

let browser;

function check(name, body) {
  it(name, async () => {
    try {
      await body();
    } catch (error) {
      await screenshotOnFailure(browser, name, error);
      throw error;
    }
  });
}

async function zoomReadout() {
  const readout = await browser.$("//footer//button[contains(., '%')]");
  const match = /(\d+)%/.exec(await readout.getText());
  assert.ok(match, "the dock shows no zoom percentage");
  return Number(match[1]);
}

describe("homedeck window", () => {
  before(async () => {
    browser = await openApp();
    await acceptConsentIfShown(browser);
  });

  after(async () => {
    await closeApp(browser);
  });

  check("opens on the Pack module with its project slide", async () => {
    await waitForModule(browser, "pack");
    await waitForSlide(browser, "01");
    const title = await browser.getTitle();
    assert.equal(title, "homedeck");
  });

  check("the switcher lists every module in order", async () => {
    const ids = await browser.execute(() =>
      [...document.querySelectorAll('nav [data-testid^="module-"]')].map((button) =>
        button.dataset.testid.replace("module-", ""),
      ),
    );
    assert.deepEqual(ids, MODULE_IDS);
  });

  check("Alt+1 to Alt+9 switch modules and F1 opens the Guide", async () => {
    for (const [index, id] of MODULE_IDS.slice(0, -1).entries()) {
      await pressAlt(browser, index + 1);
      await waitForModule(browser, id);
    }
    await browser.keys(["F1"]);
    await waitForModule(browser, "guide");
    await pressAlt(browser, 1);
    await waitForModule(browser, "pack");
  });

  check("clicking a module in the switcher activates it", async () => {
    await browser.$('[data-testid="module-disk"]').click();
    await waitForModule(browser, "disk");
    await browser.$('[data-testid="module-pack"]').click();
    await waitForModule(browser, "pack");
  });

  check("System lists processes and ports", async () => {
    await pressAlt(browser, 2);
    await waitForModule(browser, "system");
    await pressDigit(browser, 2);
    await waitForSlide(browser, "02");
    await waitForRows(browser, "process-row");
    await pressDigit(browser, 3);
    await waitForSlide(browser, "03");
    await browser.waitUntil(
      async () => /\d/.test(await browser.$('[data-testid="port-count"]').getText()),
      { timeout: 20000, timeoutMsg: "the port count never rendered" },
    );
  });

  check("Environment shows tool versions and masks secret variables", async () => {
    await pressAlt(browser, 4);
    await waitForModule(browser, "environment");
    await pressDigit(browser, 1);
    await waitForSlide(browser, "01");
    await waitForRows(browser, "tool-row");
    await pressDigit(browser, 2);
    await waitForSlide(browser, "02");
    await waitForRows(browser, "variable-row");

    const row = await browser.$(
      `//*[@data-testid="variable-row"][.//span[@title="${SECRET_VARIABLE}"]]`,
    );
    await row.waitForExist({ timeout: 20000, timeoutMsg: `${SECRET_VARIABLE} is not listed` });
    assert.ok(await row.$(".badge-warning").isExisting(), "the variable carries no masked badge");
    assert.ok(
      !(await row.getHTML()).includes(SECRET_VALUE),
      "the secret value reached the webview",
    );
  });

  check("Disk renders its volumes", async () => {
    await pressAlt(browser, 3);
    await waitForModule(browser, "disk");
    await waitForSlide(browser, "01");
    await waitForRows(browser, "volume");
  });

  check("Autostart renders its entries", async () => {
    await pressAlt(browser, 5);
    await waitForModule(browser, "autostart");
    await browser.waitUntil(
      async () => /\d/.test(await browser.$('[data-testid="autostart-count"]').getText()),
      { timeout: 20000, timeoutMsg: "the autostart count never rendered" },
    );
  });

  check("Transcription opens its Files slide with its own palette", async () => {
    await pressAlt(browser, 7);
    await waitForModule(browser, "transcribe");
    await waitForSlide(browser, "01");
    await browser.$('[data-testid="transcribe-files-slide"]').waitForExist({
      timeout: 20000,
      timeoutMsg: "the Transcription files slide never rendered",
    });
    const hook = await browser.execute(() => document.documentElement.dataset.module);
    assert.equal(hook, "transcribe");
  });

  check("Telegram opens its demo archive and finds a message in it", async () => {
    await pressAlt(browser, 8);
    await waitForModule(browser, "telegram");
    await waitForSlide(browser, "01");
    const openDemo = await browser.$('[data-testid="telegram-overview"] button.btn-primary');
    await openDemo.waitForClickable({ timeout: 20000, timeoutMsg: "no button opens the demo" });
    await openDemo.click();
    await waitForRows(browser, "telegram-chat", 3);

    await pressDigit(browser, 3);
    await waitForSlide(browser, "03");
    await browser.$('[data-testid="telegram-search"] input[type="search"]').setValue("trail");
    await waitForRows(browser, "telegram-result");
    const text = await browser.$('[data-testid="telegram-result"]').getText();
    assert.match(text, /trail/i);
  });

  check("the theme toggle switches between light and dark", async () => {
    await pressAlt(browser, 1);
    await waitForModule(browser, "pack");
    const radios = await browser.$$('[role="radiogroup"] [role="radio"]');
    assert.equal(radios.length, 3);
    const theme = () => browser.execute(() => document.documentElement.dataset.theme);

    await radios[1].click();
    await browser.waitUntil(async () => (await theme()) === "dark", {
      timeoutMsg: "no dark theme",
    });
    await radios[0].click();
    await browser.waitUntil(async () => (await theme()) === "light", {
      timeoutMsg: "no light theme",
    });
  });

  check("Ctrl+= and Ctrl+- change the zoom and Ctrl+0 restores it", async () => {
    const start = await zoomReadout();
    await browser.keys(["Control", "="]);
    await browser.waitUntil(async () => (await zoomReadout()) > start, {
      timeoutMsg: "zoom did not grow",
    });
    const grown = await zoomReadout();
    await browser.keys(["Control", "-"]);
    await browser.keys(["Control", "-"]);
    await browser.waitUntil(async () => (await zoomReadout()) < grown, {
      timeoutMsg: "zoom did not shrink",
    });
    await browser.keys(["Control", "0"]);
    await browser.waitUntil(async () => (await zoomReadout()) === start, {
      timeoutMsg: "Ctrl+0 did not return to the monitor's zoom",
    });
  });

  check("the window is still on the Pack module at the end", async () => {
    assert.equal(await activeModule(browser), "module-pack");
  });
});
