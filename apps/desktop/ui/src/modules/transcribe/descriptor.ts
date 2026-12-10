import { AudioLines, FileText, FolderInput, Package, Terminal } from "lucide-react";

import { lazySlide } from "../lazySlide";
import type { ModuleDescriptor } from "../types";

const FilesSlide = lazySlide(() => import("./FilesSlide"), "FilesSlide");
const ConsoleSlide = lazySlide(() => import("./ConsoleSlide"), "ConsoleSlide");
const ResultSlide = lazySlide(() => import("./ResultSlide"), "ResultSlide");
const ComponentsSlide = lazySlide(() => import("./ComponentsSlide"), "ComponentsSlide");

export const transcribeModule: ModuleDescriptor = {
  id: "transcribe",
  titleKey: "module.transcribe",
  icon: AudioLines,
  hue: 240,
  slides: [
    {
      id: "files",
      titleKey: "transcribe.slide.files",
      icon: FolderInput,
      Component: FilesSlide,
    },
    {
      id: "console",
      titleKey: "transcribe.slide.console",
      icon: Terminal,
      Component: ConsoleSlide,
    },
    {
      id: "result",
      titleKey: "transcribe.slide.result",
      icon: FileText,
      Component: ResultSlide,
    },
    {
      id: "components",
      titleKey: "transcribe.slide.components",
      icon: Package,
      Component: ComponentsSlide,
    },
  ],
};
