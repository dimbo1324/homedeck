import { useCallback, useEffect, useState } from "react";

import { useT } from "@/i18n/useT";
import { MODULES } from "@/modules/registry";
import { resolveActive, slideIdAt } from "@/modules/resolve";
import { ProcessActionsHost } from "@/modules/system/ProcessActionsHost";
import { usePreferences } from "@/store/preferences";
import { useShell } from "@/store/shell";

import { normalizeIndex } from "./carousel";
import { Dock } from "./Dock";
import { isEditableTarget, overlayIsOpen, ownsArrowKeys, resolveHotkey } from "./hotkeys";
import { MapOverlay } from "./MapOverlay";
import { Stage } from "./Stage";
import { TopBar } from "./TopBar";

export function Workspace() {
  const t = useT();
  const activeModule = usePreferences((state) => state.activeModule);
  const slideByModule = usePreferences((state) => state.slideByModule);
  const setActiveModule = usePreferences((state) => state.setActiveModule);
  const setSlide = usePreferences((state) => state.setSlide);
  const mapOpen = useShell((state) => state.mapOpen);
  const setMapOpen = useShell((state) => state.setMapOpen);
  const focused = useShell((state) => state.focused);
  const setFocused = useShell((state) => state.setFocused);
  const dropTarget = useShell((state) => state.dropTarget);
  const [lastStep, setLastStep] = useState<number | undefined>(undefined);

  const { module, moduleIndex, slideIndex } = resolveActive(MODULES, activeModule, slideByModule);
  const count = module.slides.length;

  const goToSlide = useCallback(
    (index: number, step?: 1 | -1) => {
      setLastStep(step);
      setSlide(module.id, slideIdAt(module, normalizeIndex(index, count)));
    },
    [module, count, setSlide],
  );

  const goToModule = useCallback(
    (index: number) => {
      const target = MODULES[index];
      if (target) setActiveModule(target.id);
    },
    [setActiveModule],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const action = resolveHotkey(event, {
        slideCount: count,
        moduleCount: MODULES.length,
        digitModules: MODULES.length - 1,
        mapOpen,
        focused,
        editable: isEditableTarget(event.target),
        ownsArrows: ownsArrowKeys(event.target),
        blocked: overlayIsOpen(),
      });
      if (!action) return;
      event.preventDefault();
      switch (action.type) {
        case "slide-step":
          goToSlide(slideIndex + action.step, action.step);
          break;
        case "slide":
          goToSlide(action.index);
          break;
        case "module":
          goToModule(action.index);
          break;
        case "map-toggle":
          setMapOpen(!mapOpen);
          break;
        case "map-close":
          setMapOpen(false);
          break;
        case "focus-toggle":
          setFocused(!focused);
          break;
        case "focus-exit":
          setFocused(false);
          break;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [count, focused, goToModule, goToSlide, mapOpen, setFocused, setMapOpen, slideIndex]);

  return (
    <div className="relative flex h-full flex-col overflow-hidden" data-focused={focused}>
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_70%_45%_at_50%_-10%,var(--bg-glow),transparent_70%)]"
      />
      {!focused && <TopBar modules={MODULES} activeIndex={moduleIndex} onModule={goToModule} />}
      <Stage
        key={module.id}
        module={module}
        activeIndex={slideIndex}
        lastStep={lastStep}
        onStep={(step) => goToSlide(slideIndex + step, step)}
      />
      {!focused && (
        <Dock module={module} activeIndex={slideIndex} onSlide={(index) => goToSlide(index)} />
      )}
      {mapOpen && (
        <MapOverlay
          modules={MODULES}
          moduleIndex={moduleIndex}
          slideIndex={slideIndex}
          onModule={(index) => goToModule(index)}
          onSlide={(index) => {
            goToSlide(index);
            setMapOpen(false);
          }}
          onClose={() => setMapOpen(false)}
        />
      )}
      <ProcessActionsHost />
      {dropTarget && (
        <div className="fade-in pointer-events-none fixed inset-0 z-[60] grid place-items-center bg-[var(--scrim)] p-8">
          <div className="rounded-[var(--radius-lg)] border-2 border-dashed border-accent bg-surface-1 px-10 py-8 text-[length:var(--text-md)] font-medium">
            {dropTarget === "sterile"
              ? t("shell.dropSterile")
              : dropTarget === "transcribe"
                ? t("shell.dropTranscribe")
                : t("shell.dropActive")}
          </div>
        </div>
      )}
    </div>
  );
}
