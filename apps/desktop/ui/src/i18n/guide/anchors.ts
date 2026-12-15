// The Guide's table of contents. Help topics point at these anchors, so the type below
// makes a link to a section that does not exist a compile error.
export const GUIDE_SECTIONS = [
  { anchor: "start", level: 1 },
  { anchor: "shortcuts", level: 1 },
  { anchor: "pack", level: 1 },
  { anchor: "pack-project", level: 2 },
  { anchor: "pack-safety", level: 2 },
  { anchor: "pack-presets", level: 2 },
  { anchor: "pack-preview", level: 2 },
  { anchor: "pack-export", level: 2 },
  { anchor: "pack-single", level: 2 },
  { anchor: "pack-result", level: 2 },
  { anchor: "pack-ai", level: 2 },
  { anchor: "pack-analytics", level: 2 },
  { anchor: "pack-history", level: 2 },
  { anchor: "pack-sterile", level: 2 },
  { anchor: "system", level: 1 },
  { anchor: "system-processes", level: 2 },
  { anchor: "system-actions", level: 2 },
  { anchor: "system-ports", level: 2 },
  { anchor: "disk", level: 1 },
  { anchor: "environment", level: 1 },
  { anchor: "autostart", level: 1 },
  { anchor: "inventory", level: 1 },
  { anchor: "transcribe", level: 1 },
  { anchor: "transcribe-components", level: 2 },
  { anchor: "transcribe-updates", level: 2 },
  { anchor: "telegram", level: 1 },
  { anchor: "telegram-search", level: 2 },
  { anchor: "assistant", level: 1 },
  { anchor: "settings", level: 1 },
  { anchor: "privacy", level: 1 },
] as const;

export type GuideAnchor = (typeof GUIDE_SECTIONS)[number]["anchor"];

/** `body` is plain text: paragraphs are separated by a blank line, and a paragraph whose
 * lines all start with "- " is a list. */
export interface GuideEntry {
  title: string;
  body: string;
}

export type GuideContent = Record<GuideAnchor, GuideEntry>;
