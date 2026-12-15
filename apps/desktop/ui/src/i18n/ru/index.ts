import type { TranslationKey } from "../en";
import { assistantRu } from "./assistant";
import { commandErrorsRu } from "./commandErrors";
import { diskRu } from "./disk";
import { guideUiRu } from "./guideUi";
import { helpPackRu } from "./helpPack";
import { helpModulesRu } from "./helpModules";
import { helpSettingsRu } from "./helpSettings";
import { helpSlidesRu } from "./helpSlides";
import { helpInventoryRu } from "./helpInventory";
import { inspectRu } from "./inspect";
import { inventoryRu } from "./inventory";
import { inventorySectionsRu } from "./inventorySections";
import { helpTelegramRu } from "./helpTelegram";
import { helpTranscribeRu } from "./helpTranscribe";
import { telegramRu } from "./telegram";
import { transcribeRu } from "./transcribe";
import { systemActionsRu } from "./systemActions";
import { packExportRu } from "./packExport";
import { packReasonsRu } from "./packReasons";
import { packResultRu } from "./packResult";
import { packSetupRu } from "./packSetup";
import { shellRu } from "./shell";
import { singleFileRu } from "./singleFile";
import { systemRu } from "./system";

export const RU_PARTS = [
  shellRu,
  packSetupRu,
  packExportRu,
  singleFileRu,
  packResultRu,
  packReasonsRu,
  systemRu,
  systemActionsRu,
  commandErrorsRu,
  diskRu,
  inspectRu,
  guideUiRu,
  helpPackRu,
  helpSlidesRu,
  helpSettingsRu,
  helpModulesRu,
  inventoryRu,
  inventorySectionsRu,
  helpInventoryRu,
  transcribeRu,
  helpTranscribeRu,
  telegramRu,
  helpTelegramRu,
  assistantRu,
] as const;

export const ru: Record<TranslationKey, string> = {
  ...shellRu,
  ...packSetupRu,
  ...packExportRu,
  ...singleFileRu,
  ...packResultRu,
  ...packReasonsRu,
  ...systemRu,
  ...systemActionsRu,
  ...commandErrorsRu,
  ...diskRu,
  ...inspectRu,
  ...guideUiRu,
  ...helpPackRu,
  ...helpSlidesRu,
  ...helpSettingsRu,
  ...helpModulesRu,
  ...inventoryRu,
  ...inventorySectionsRu,
  ...helpInventoryRu,
  ...transcribeRu,
  ...helpTranscribeRu,
  ...telegramRu,
  ...helpTelegramRu,
  ...assistantRu,
};
