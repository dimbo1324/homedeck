import { assistantModule } from "./assistant/descriptor";
import { autostartModule } from "./autostart/descriptor";
import { diskModule } from "./disk/descriptor";
import { environmentModule } from "./environment/descriptor";
import { guideModule } from "./guide/descriptor";
import { inventoryModule } from "./inventory/descriptor";
import { packModule } from "./pack/descriptor";
import { assertUniqueIds } from "./resolve";
import { systemModule } from "./system/descriptor";
import { telegramModule } from "./telegram/descriptor";
import { transcribeModule } from "./transcribe/descriptor";
import type { ModuleDescriptor } from "./types";

/** Every module the application has, in switcher order (Alt+1, Alt+2, …); the Guide stays last and has F1. */
export const MODULES: ReadonlyArray<ModuleDescriptor> = [
  packModule,
  systemModule,
  diskModule,
  environmentModule,
  autostartModule,
  inventoryModule,
  transcribeModule,
  telegramModule,
  assistantModule,
  guideModule,
];

assertUniqueIds(MODULES);
