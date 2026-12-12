import { Eye, Languages, LayoutGrid, Loader2, Monitor, Moon, Sun } from "lucide-react";

import type { ThemePreference } from "@/api/types";
import { useT } from "@/i18n/useT";
import { cn } from "@/lib/cn";
import { baseName } from "@/lib/paths";
import { BRAND_LOGO } from "@/lib/theme";
import type { ModuleDescriptor } from "@/modules/types";
import { chooseLanguage, chooseTheme } from "@/store/appearance";
import { useArchiveRun } from "@/store/pack/archiveRun";
import { useSession } from "@/store/pack/session";
import { usePreferences } from "@/store/preferences";
import { useShell } from "@/store/shell";

interface TopBarProps {
  modules: ReadonlyArray<ModuleDescriptor>;
  activeIndex: number;
  onModule(index: number): void;
}

const THEME_ICONS: { value: ThemePreference; icon: typeof Sun }[] = [
  { value: "light", icon: Sun },
  { value: "dark", icon: Moon },
  { value: "system", icon: Monitor },
];

export function TopBar({ modules, activeIndex, onModule }: TopBarProps) {
  const t = useT();
  const theme = usePreferences((state) => state.theme);
  const language = usePreferences((state) => state.language);
  const project = useSession((state) => state.project);
  const watching = useSession((state) => state.watchActive);
  const exporting = useArchiveRun((state) => state.running);
  const setMapOpen = useShell((state) => state.setMapOpen);

  return (
    <header className="relative z-30 flex h-[var(--layout-topbar)] shrink-0 items-center gap-4 border-b border-line bg-surface-1/80 px-3 backdrop-blur">
      <div className="flex shrink-0 items-center gap-2">
        <img
          src={BRAND_LOGO}
          alt=""
          data-testid="brand-logo"
          className="size-7 rounded-[var(--radius-sm)]"
        />
        <span className="text-[length:var(--text-md)] font-semibold tracking-tight">
          {t("app.title")}
        </span>
      </div>

      <nav aria-label={t("shell.modules")} className="flex h-full items-stretch">
        {modules.map((module, index) => {
          const active = index === activeIndex;
          const Icon = module.icon;
          return (
            <button
              key={module.id}
              type="button"
              aria-current={active ? "page" : undefined}
              title={t(module.titleKey)}
              aria-label={t(module.titleKey)}
              data-testid={`module-${module.id}`}
              onClick={() => onModule(index)}
              className={cn(
                "relative flex items-center gap-2 px-2.5 text-[length:var(--text-sm)] font-medium transition-colors",
                active ? "text-fg" : "text-fg-3 hover:text-fg",
              )}
            >
              <Icon className={cn("size-4", active && "text-accent")} aria-hidden />
              {/* Nine names do not fit beside the controls in a window narrower than 1400 px,
                  so there only the active one keeps its name; the rest keep their icon. */}
              <span className={cn(!active && "sr-only min-[1400px]:not-sr-only")}>
                {t(module.titleKey)}
              </span>
              <span
                aria-hidden
                className={cn(
                  "absolute inset-x-2 bottom-0 h-[2px] rounded-t transition-colors",
                  active ? "bg-accent" : "bg-transparent",
                )}
              />
            </button>
          );
        })}
      </nav>

      <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
        <span
          className="num hidden min-w-0 truncate rounded-[var(--radius-xs)] border border-line px-2 py-0.5 text-[length:var(--text-xs)] text-fg-2 xl:inline"
          title={project?.root}
        >
          {project ? baseName(project.root) : t("shell.noProject")}
        </span>
        {watching && (
          <span className="badge badge-accent" title={t("shell.watchOn")}>
            <Eye className="size-3" aria-hidden />
          </span>
        )}
        {exporting && (
          <span className="badge badge-accent" title={t("shell.exporting")}>
            <Loader2 className="spin size-3" aria-hidden />
          </span>
        )}
        <button
          type="button"
          className="btn btn-ghost btn-sm"
          onClick={() => chooseLanguage(language === "en" ? "ru" : "en")}
          title={t("shell.languageSwitch")}
          aria-label={t("shell.languageSwitch")}
        >
          <Languages className="size-3.5" aria-hidden />
          {language.toUpperCase()}
        </button>
        <div
          role="radiogroup"
          aria-label={t("shell.theme")}
          className="flex rounded-[var(--radius-sm)] border border-line p-px"
        >
          {THEME_ICONS.map(({ value, icon: Icon }) => (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={theme === value}
              aria-label={t(`shell.theme.${value}`)}
              title={t(`shell.theme.${value}`)}
              onClick={() => chooseTheme(value)}
              className={cn(
                "grid size-6 place-items-center rounded-[calc(var(--radius-sm)-2px)] transition-colors",
                theme === value ? "bg-accent text-on-accent" : "text-fg-3 hover:text-fg",
              )}
            >
              <Icon className="size-3.5" aria-hidden />
            </button>
          ))}
        </div>
        <button
          type="button"
          className="btn btn-sm"
          onClick={() => setMapOpen(true)}
          title={t("shell.mapHint")}
        >
          <LayoutGrid className="size-3.5" aria-hidden />
          <span className="sr-only xl:not-sr-only">{t("shell.map")}</span>
        </button>
      </div>
    </header>
  );
}
