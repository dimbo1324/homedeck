// English strings, one file per area. Every `ru/` file is typed against its English twin,
// so a key missing or extra there fails the type check rather than falling back at runtime.
import { assistantEn } from "./assistant";
import { commandErrorsEn } from "./commandErrors";
import { diskEn } from "./disk";
import { guideUiEn } from "./guideUi";
import { helpPackEn } from "./helpPack";
import { helpModulesEn } from "./helpModules";
import { helpSettingsEn } from "./helpSettings";
import { helpSlidesEn } from "./helpSlides";
import { helpInventoryEn } from "./helpInventory";
import { inspectEn } from "./inspect";
import { inventoryEn } from "./inventory";
import { inventorySectionsEn } from "./inventorySections";
import { helpTelegramEn } from "./helpTelegram";
import { helpTranscribeEn } from "./helpTranscribe";
import { telegramEn } from "./telegram";
import { transcribeEn } from "./transcribe";
import { systemActionsEn } from "./systemActions";
import { packExportEn } from "./packExport";
import { packReasonsEn } from "./packReasons";
import { packResultEn } from "./packResult";
import { packSetupEn } from "./packSetup";
import { shellEn } from "./shell";
import { singleFileEn } from "./singleFile";
import { systemEn } from "./system";

export const EN_PARTS = [
  shellEn,
  packSetupEn,
  packExportEn,
  singleFileEn,
  packResultEn,
  packReasonsEn,
  systemEn,
  systemActionsEn,
  commandErrorsEn,
  diskEn,
  inspectEn,
  guideUiEn,
  helpPackEn,
  helpSlidesEn,
  helpSettingsEn,
  helpModulesEn,
  inventoryEn,
  inventorySectionsEn,
  helpInventoryEn,
  transcribeEn,
  helpTranscribeEn,
  telegramEn,
  helpTelegramEn,
  assistantEn,
] as const;

export const en = {
  ...shellEn,
  ...packSetupEn,
  ...packExportEn,
  ...singleFileEn,
  ...packResultEn,
  ...packReasonsEn,
  ...systemEn,
  ...systemActionsEn,
  ...commandErrorsEn,
  ...diskEn,
  ...inspectEn,
  ...guideUiEn,
  ...helpPackEn,
  ...helpSlidesEn,
  ...helpSettingsEn,
  ...helpModulesEn,
  ...inventoryEn,
  ...inventorySectionsEn,
  ...helpInventoryEn,
  ...transcribeEn,
  ...helpTranscribeEn,
  ...telegramEn,
  ...helpTelegramEn,
  ...assistantEn,
} as const;

export type TranslationKey = keyof typeof en;
