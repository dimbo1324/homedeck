import { BookOpen, Bot, MessagesSquare, SlidersHorizontal } from "lucide-react";

import { lazySlide } from "../lazySlide";
import type { ModuleDescriptor } from "../types";

const ChatSlide = lazySlide(() => import("./ChatSlide"), "ChatSlide");
const KnowledgeSlide = lazySlide(() => import("./KnowledgeSlide"), "KnowledgeSlide");
const ModelsSlide = lazySlide(() => import("./ModelsSlide"), "ModelsSlide");

export const assistantModule: ModuleDescriptor = {
  id: "assistant",
  titleKey: "module.assistant",
  icon: Bot,
  hue: 250,
  slides: [
    { id: "chat", titleKey: "assistant.slide.chat", icon: MessagesSquare, Component: ChatSlide },
    {
      id: "knowledge",
      titleKey: "assistant.slide.knowledge",
      icon: BookOpen,
      Component: KnowledgeSlide,
    },
    {
      id: "models",
      titleKey: "assistant.slide.models",
      icon: SlidersHorizontal,
      Component: ModelsSlide,
    },
  ],
};
