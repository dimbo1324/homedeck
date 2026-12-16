// The one registry of help topics. Each id maps to the Guide section that explains it
// in full; the two texts (a short tooltip and a fuller dialog body) live in the
// dictionaries as `help.<id>.short` and `help.<id>.body`, in both languages.
import type { GuideAnchor } from "../guide/anchors";
import type { Translate } from "../translate";

export const HELP_ANCHORS = {
  "slide.pack.project": "pack-project",
  "slide.pack.settings": "settings",
  "slide.pack.security": "pack-safety",
  "slide.pack.preview": "pack-preview",
  "slide.pack.export": "pack-export",
  "slide.pack.result": "pack-result",
  "slide.pack.analytics": "pack-analytics",
  "slide.pack.history": "pack-history",
  "slide.pack.sterile": "pack-sterile",
  "slide.system.overview": "system",
  "slide.system.processes": "system-processes",
  "slide.system.ports": "system-ports",
  "slide.disk.volumes": "disk",
  "slide.disk.scan": "disk",
  "slide.disk.largest": "disk",
  "slide.disk.reclaim": "disk",
  "slide.environment.tools": "environment",
  "slide.environment.variables": "environment",
  "slide.environment.path": "environment",
  "slide.autostart.entries": "autostart",
  "slide.inventory.start": "inventory",
  "slide.inventory.questions": "inventory",
  "slide.inventory.progress": "inventory",
  "slide.inventory.result": "inventory",
  "inventory.destination": "inventory",
  "inventory.groups": "inventory",
  "inventory.admin": "inventory",
  "inventory.secrets": "inventory",
  "inventory.countdown": "inventory",
  "inventory.statuses": "inventory",
  "slide.transcribe.files": "transcribe",
  "slide.transcribe.console": "transcribe",
  "slide.transcribe.result": "transcribe",
  "slide.transcribe.components": "transcribe-components",
  "transcribe.files": "transcribe",
  "transcribe.language": "transcribe",
  "transcribe.model": "transcribe",
  "transcribe.speakers": "transcribe",
  "transcribe.device": "transcribe",
  "transcribe.speech": "transcribe",
  "transcribe.cleanAudio": "transcribe",
  "transcribe.hotwords": "transcribe",
  "transcribe.formats": "transcribe",
  "transcribe.parallel": "transcribe",
  "transcribe.destination": "transcribe",
  "transcribe.toolsFolder": "transcribe-components",
  "transcribe.engines": "transcribe-components",
  "transcribe.layers": "transcribe-components",
  "transcribe.updates": "transcribe-updates",
  "transcribe.add": "transcribe-components",
  "transcribe.prefs": "transcribe-components",
  "transcribe.compare": "transcribe-components",
  "slide.telegram.overview": "telegram",
  "slide.telegram.library": "telegram",
  "slide.telegram.search": "telegram-search",
  "slide.telegram.data": "telegram",
  "slide.telegram.settings": "telegram",
  "slide.assistant.chat": "assistant",
  "slide.assistant.models": "assistant",
  "slide.assistant.knowledge": "assistant",
  "knowledge.notes": "assistant",
  "knowledge.topics": "assistant",
  "knowledge.packs": "telegram",
  "assistant.sent": "assistant",
  "assistant.sources": "assistant",
  "telegram.demo": "telegram",
  "telegram.query": "telegram-search",
  "telegram.period": "telegram-search",
  "telegram.index": "telegram-search",
  "telegram.names": "telegram",
  "telegram.check": "telegram",
  "telegram.floor": "telegram",
  "telegram.collector": "telegram",
  "telegram.login": "telegram",
  "telegram.apikeys": "telegram",
  "telegram.dialogs": "telegram",
  "telegram.upkeep": "telegram",
  "telegram.media": "telegram",
  "telegram.import": "telegram",
  "pack.resolution": "pack-project",
  "pack.safeMode": "pack-safety",
  "pack.scan": "pack-safety",
  "pack.profile": "pack-presets",
  "pack.preset": "pack-presets",
  "pack.estimates": "pack-preview",
  "pack.overrides": "pack-preview",
  "pack.explain": "pack-preview",
  "pack.output": "pack-export",
  "pack.archiveFormat": "pack-export",
  "pack.destination": "pack-export",
  "single.format": "pack-single",
  "single.paths": "pack-single",
  "single.safety": "pack-single",
  "single.scope": "pack-single",
  "single.split": "pack-single",
  "single.tree": "pack-single",
  "single.plan": "pack-single",
  "single.clipboard": "pack-single",
  "result.reports": "pack-result",
  "result.dashboard": "pack-result",
  "result.overview": "pack-result",
  "result.onboarding": "pack-result",
  "result.checklist": "pack-result",
  "result.handoff": "pack-ai",
  "result.ask": "pack-ai",
  "analytics.risk": "pack-analytics",
  "analytics.stack": "pack-analytics",
  "history.scope": "pack-history",
  "history.compare": "pack-history",
  "sterile.source": "pack-sterile",
  "sterile.destination": "pack-sterile",
  "sterile.safety": "pack-sterile",
  "sterile.archive": "pack-sterile",
  "profile.quick": "pack-presets",
  "profile.full": "pack-presets",
  "profile.ai_review": "pack-presets",
  "profile.security": "pack-presets",
  "profile.minimal": "pack-presets",
  "preset.claude-code": "pack-presets",
  "preset.chatgpt": "pack-presets",
  "preset.code-review": "pack-presets",
  "preset.security-audit": "pack-presets",
  "preset.onboarding": "pack-presets",
  "preset.pr-review": "pack-presets",
  "settings.save": "settings",
  "settings.diffMode": "settings",
  "settings.diffRefs": "settings",
  "settings.redactSecrets": "pack-safety",
  "settings.redactionLabels": "pack-safety",
  "settings.strictChecksums": "pack-safety",
  "settings.includeGitPatch": "settings",
  "settings.keepStaging": "settings",
  "settings.tokenBudget": "pack-preview",
  "settings.developerContext": "settings",
  "settings.watch": "settings",
  "settings.watchClipboard": "settings",
  "settings.uiZoom": "settings",
  "settings.artifactLanguage": "settings",
  "settings.logVerbose": "settings",
  "settings.openFolder": "settings",
  "settings.aiPanel": "pack-ai",
  "settings.aiEnabled": "pack-ai",
  "settings.aiModel": "pack-ai",
  "settings.aiKey": "pack-ai",
  "settings.aiQuestion": "pack-ai",
  "settings.transfer": "settings",
  "system.safety": "system-actions",
  "system.autoRefresh": "system",
  "system.slow": "system",
  "system.network": "system-processes",
  "system.managed": "system-actions",
  "system.devPorts": "system-ports",
  "disk.readOnly": "disk",
  "disk.unreadable": "disk",
  "disk.links": "disk",
  "disk.breakdown": "disk",
  "disk.reclaim": "disk",
  "env.readOnly": "environment",
  "env.masked": "environment",
  "env.pathOrder": "environment",
  "autostart.toggle": "autostart",
  "autostart.machineWide": "autostart",
  "autostart.elevated": "autostart",
  "autostart.nextLogin": "autostart",
  "autostart.unsupported": "autostart",
} as const satisfies Record<string, GuideAnchor>;

export type HelpTopicId = keyof typeof HELP_ANCHORS;

export interface HelpTopic {
  id: HelpTopicId;
  short: string;
  body: string;
  guideAnchor: GuideAnchor;
}

export const HELP_TOPIC_IDS = Object.keys(HELP_ANCHORS) as HelpTopicId[];

export function isHelpTopicId(id: string): id is HelpTopicId {
  return Object.hasOwn(HELP_ANCHORS, id);
}

export function helpTopic(t: Translate, id: HelpTopicId): HelpTopic {
  return {
    id,
    short: t(`help.${id}.short`),
    body: t(`help.${id}.body`),
    guideAnchor: HELP_ANCHORS[id],
  };
}

const PRESET_IDS: Record<string, HelpTopicId> = {
  "Claude Code": "preset.claude-code",
  ChatGPT: "preset.chatgpt",
  "Code Review": "preset.code-review",
  "Security Audit": "preset.security-audit",
  Онбординг: "preset.onboarding",
  "PR Review": "preset.pr-review",
};

/** The help topic of a built-in preset, by the name the backend reports it under. */
export function presetTopicId(name: string): HelpTopicId | null {
  return PRESET_IDS[name] ?? null;
}

/** The help topic of an export profile, by its stable key. */
export function profileTopicId(key: string): HelpTopicId | null {
  const id = `profile.${key}`;
  return isHelpTopicId(id) ? id : null;
}

/** The help topic of a whole screen, when it has one. */
export function slideTopicId(moduleId: string, slideId: string): HelpTopicId | null {
  const id = `slide.${moduleId}.${slideId}`;
  return isHelpTopicId(id) ? id : null;
}
