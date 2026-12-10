import { type ReactNode, useId } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { languageName } from "@/lib/transcribe/languages";
import { Field } from "@/ui/layout";

interface NumberFieldProps {
  label: string;
  value: number;
  min: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  onChange(value: number): void;
  hint?: ReactNode;
  className?: string;
}

export function NumberField({
  label,
  value,
  min,
  max,
  step = 1,
  disabled,
  onChange,
  hint,
  className,
}: NumberFieldProps) {
  const id = useId();
  return (
    <Field label={label} htmlFor={id} hint={hint} className={className}>
      <input
        id={id}
        type="number"
        className="input num"
        value={Number.isFinite(value) ? value : ""}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={(event) => {
          const parsed = Number(event.target.value);
          if (event.target.value !== "" && Number.isFinite(parsed)) onChange(parsed);
        }}
      />
    </Field>
  );
}

interface CheckProps {
  label: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange(checked: boolean): void;
}

export function Check({ label, checked, disabled, onChange }: CheckProps) {
  return (
    <label className="flex cursor-pointer items-center gap-2 text-[length:var(--text-sm)]">
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className="min-w-0">{label}</span>
    </label>
  );
}

interface LanguageSelectProps {
  codes: ReadonlyArray<string>;
  value: string;
  label: string;
  /** A first option meaning "no choice made here". */
  inherit?: string;
  disabled?: boolean;
  onChange(code: string): void;
  className?: string;
}

export function LanguageSelect({
  codes,
  value,
  label,
  inherit,
  disabled,
  onChange,
  className,
}: LanguageSelectProps) {
  const language = useLanguage();
  const t = useT();
  const options = value && !codes.includes(value) ? [...codes, value] : codes;
  return (
    <select
      className={className ?? "select"}
      aria-label={label}
      value={value}
      disabled={disabled}
      onChange={(event) => onChange(event.target.value)}
    >
      {inherit !== undefined && <option value="">{inherit}</option>}
      {options.map((code) => (
        <option key={code} value={code}>
          {`${languageName(code, language)} (${code})`}
        </option>
      ))}
      {options.length === 0 && <option value="">{t("transcribe.none")}</option>}
    </select>
  );
}
