import type { LucideIcon } from "lucide-react";
import {
  Activity,
  AudioLines,
  Bot,
  ClipboardList,
  EyeOff,
  FolderSearch,
  Globe,
  HardDriveDownload,
  PackageX,
  PanelBottom,
  Power,
  ScanSearch,
} from "lucide-react";
import { useState } from "react";

import { closeAppWindow } from "@/api/client";
import type { TranslationKey } from "@/i18n/translate";
import { LANGUAGES } from "@/i18n/translate";
import { useT } from "@/i18n/useT";
import { CONSENT_VERSION } from "@/lib/consent";
import { BRAND_LOGO } from "@/lib/theme";
import { usePreferences } from "@/store/preferences";

const POINTS: { icon: LucideIcon; key: TranslationKey }[] = [
  { icon: FolderSearch, key: "consent.read" },
  { icon: HardDriveDownload, key: "consent.write" },
  { icon: Activity, key: "consent.system" },
  { icon: ScanSearch, key: "consent.inspect" },
  { icon: Power, key: "consent.autostart" },
  { icon: ClipboardList, key: "consent.inventory" },
  { icon: AudioLines, key: "consent.transcribe" },
  { icon: Bot, key: "consent.assistant" },
  { icon: PanelBottom, key: "consent.tray" },
  { icon: PackageX, key: "consent.update" },
  { icon: EyeOff, key: "consent.telemetry" },
  { icon: Globe, key: "consent.network" },
];

/** Shown before any workspace is usable, on first launch and whenever `CONSENT_VERSION`
 * moves past what was accepted. */
export function ConsentGate() {
  const t = useT();
  const language = usePreferences((state) => state.language);
  const setLanguage = usePreferences((state) => state.setLanguage);
  const acceptConsent = usePreferences((state) => state.acceptConsent);
  const [quitUnavailable, setQuitUnavailable] = useState(false);

  const quit = async () => {
    const closed = await closeAppWindow().catch(() => false);
    if (!closed) setQuitUnavailable(true);
  };

  return (
    <div className="grid h-full place-items-center overflow-auto bg-app p-6">
      <section
        role="dialog"
        aria-modal="true"
        aria-labelledby="consent-title"
        className="pop-in w-full max-w-xl rounded-[var(--radius-lg)] border border-line bg-surface-1 shadow-[var(--shadow)]"
      >
        <header className="flex items-center gap-3 border-b border-line px-6 py-4">
          <img src={BRAND_LOGO} alt="" className="size-10 rounded-[var(--radius-md)]" />
          <div className="min-w-0 flex-1">
            <h1
              id="consent-title"
              className="text-[length:var(--text-xl)] font-semibold tracking-tight"
            >
              {t("consent.title")}
            </h1>
            <p className="text-[length:var(--text-xs)] text-fg-3">{t("app.tagline")}</p>
          </div>
          <div className="flex gap-1">
            {LANGUAGES.map((entry) => (
              <button
                key={entry.code}
                type="button"
                aria-pressed={language === entry.code}
                onClick={() => setLanguage(entry.code)}
                className={
                  language === entry.code ? "btn btn-sm btn-primary" : "btn btn-sm btn-ghost"
                }
              >
                {entry.short}
              </button>
            ))}
          </div>
        </header>
        <div className="flex flex-col gap-3 px-6 py-5">
          <p className="text-[length:var(--text-sm)] text-fg-2">{t("consent.lede")}</p>
          <ul className="flex flex-col gap-2.5">
            {POINTS.map(({ icon: Icon, key }) => (
              <li key={key} className="flex items-start gap-3 text-[length:var(--text-sm)]">
                <Icon className="mt-0.5 size-4 shrink-0 text-accent" aria-hidden />
                <span>{t(key)}</span>
              </li>
            ))}
          </ul>
          {quitUnavailable && (
            <p role="status" className="text-[length:var(--text-xs)] text-warning">
              {t("consent.quitUnavailable")}
            </p>
          )}
        </div>
        <footer className="flex flex-wrap justify-end gap-2 border-t border-line px-6 py-4">
          <button type="button" className="btn" onClick={() => void quit()}>
            {t("consent.quit")}
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => acceptConsent(CONSENT_VERSION)}
          >
            {t("consent.accept")}
          </button>
        </footer>
      </section>
    </div>
  );
}
