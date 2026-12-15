import { Database, LayoutDashboard, ListChecks, Search, Send, Settings } from "lucide-react";

import { lazySlide } from "../lazySlide";
import type { ModuleDescriptor } from "../types";

const OverviewSlide = lazySlide(() => import("./OverviewSlide"), "OverviewSlide");
const LibrarySlide = lazySlide(() => import("./LibrarySlide"), "LibrarySlide");
const SearchSlide = lazySlide(() => import("./SearchSlide"), "SearchSlide");
const DataSlide = lazySlide(() => import("./DataSlide"), "DataSlide");
const SettingsSlide = lazySlide(() => import("./SettingsSlide"), "SettingsSlide");

export const telegramModule: ModuleDescriptor = {
  id: "telegram",
  titleKey: "module.telegram",
  icon: Send,
  hue: 242,
  slides: [
    {
      id: "overview",
      titleKey: "telegram.slide.overview",
      icon: LayoutDashboard,
      Component: OverviewSlide,
    },
    {
      id: "library",
      titleKey: "telegram.slide.library",
      icon: ListChecks,
      Component: LibrarySlide,
    },
    { id: "search", titleKey: "telegram.slide.search", icon: Search, Component: SearchSlide },
    { id: "data", titleKey: "telegram.slide.data", icon: Database, Component: DataSlide },
    {
      id: "settings",
      titleKey: "telegram.slide.settings",
      icon: Settings,
      Component: SettingsSlide,
    },
  ],
};
