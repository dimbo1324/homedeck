// The sign-in wizard: the account's own keys, then the phone number, the code Telegram
// sends and, when the account has one, the two-step password. The code and the password
// live in this component's state for the length of one call and are never kept anywhere.
import { KeyRound, ShieldCheck } from "lucide-react";
import { type FormEvent, useState } from "react";

import { useT } from "@/i18n/useT";
import {
  clearApiHash,
  restartLogin,
  saveApiHash,
  saveApiId,
  signInCode,
  signInPassword,
  signInStart,
  useTelegramCollector,
} from "@/store/telegram/collector";
import { Field, Panel } from "@/ui/layout";

const PROBLEMS = [
  "wrong_code",
  "code_expired",
  "wrong_password",
  "bad_phone",
  "flood_wait",
  "peer_flood",
  "network",
  "other",
] as const;

type Problem = (typeof PROBLEMS)[number];

const problemKey = (code: string | null): Problem =>
  PROBLEMS.find((problem) => problem === code) ?? "other";

export function SignInWizard({ onDone }: { onDone?: () => void }) {
  const t = useT();
  const settings = useTelegramCollector((state) => state.settings);
  const login = useTelegramCollector((state) => state.login);
  const busy = useTelegramCollector((state) => state.busy);
  const [apiId, setApiId] = useState("");
  const [apiHash, setApiHash] = useState("");
  const [phone, setPhone] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [localProblem, setLocalProblem] = useState<string | null>(null);

  const configured = (settings?.api_id ?? 0) > 0 && settings?.api_hash_stored === true;
  const step =
    login?.step === "authorized"
      ? "done"
      : login?.step === "need_password"
        ? "password"
        : login?.step === "need_code"
          ? "code"
          : configured
            ? "phone"
            : "keys";

  const saveKeys = async (event: FormEvent) => {
    event.preventDefault();
    const id = Number(apiId.trim());
    if (!Number.isInteger(id) || id <= 0) {
      setLocalProblem(t("telegram.login.apiId.bad"));
      return;
    }
    if (apiHash.trim().length < 8) {
      setLocalProblem(t("telegram.login.apiHash.bad"));
      return;
    }
    setLocalProblem(null);
    await saveApiId(id);
    await saveApiHash(apiHash.trim());
    setApiHash("");
  };

  const submitPhone = (event: FormEvent) => {
    event.preventDefault();
    if (!phone.trim()) return;
    void signInStart(phone.trim());
    setPhone("");
  };

  const submitCode = (event: FormEvent) => {
    event.preventDefault();
    if (!code.trim()) return;
    void signInCode(code.trim());
    setCode("");
  };

  const submitPassword = (event: FormEvent) => {
    event.preventDefault();
    if (!password) return;
    void signInPassword(password);
    setPassword("");
  };

  const problem = login?.problem ?? null;

  return (
    <Panel title={t("telegram.login.title")} help="telegram.login">
      <div className="flex max-w-[52rem] flex-col gap-4">
        <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.login.text")}</p>
        {localProblem !== null && (
          <p className="text-[length:var(--text-sm)] text-danger" role="alert">
            {localProblem}
          </p>
        )}
        {problem !== null && (
          <p className="text-[length:var(--text-sm)] text-danger" role="alert">
            {t(`telegram.login.problem.${problemKey(problem)}`, {
              seconds: login?.wait_seconds ?? 0,
              code: problem,
            })}
          </p>
        )}

        {step === "keys" && (
          <form className="flex flex-col gap-3" onSubmit={(event) => void saveKeys(event)}>
            <p className="text-[length:var(--text-sm)] text-fg-2">
              {t("telegram.login.keys.text")}
            </p>
            {settings?.credential_store_ok === false && (
              <p className="text-[length:var(--text-sm)] text-warning">
                {t("telegram.login.storeMissing")}
              </p>
            )}
            <div className="grid gap-3 sm:grid-cols-2">
              <Field
                htmlFor="telegram-login-api-id"
                label={t("telegram.login.apiId")}
                hint={t("telegram.login.apiId.hint")}
              >
                <input
                  id="telegram-login-api-id"
                  className="input num"
                  inputMode="numeric"
                  autoComplete="off"
                  value={apiId}
                  onChange={(event) => setApiId(event.target.value)}
                  disabled={busy}
                />
              </Field>
              <Field
                htmlFor="telegram-login-api-hash"
                label={t("telegram.login.apiHash")}
                hint={t("telegram.login.apiHash.hint")}
              >
                <input
                  id="telegram-login-api-hash"
                  className="input num"
                  type="password"
                  autoComplete="off"
                  value={apiHash}
                  onChange={(event) => setApiHash(event.target.value)}
                  disabled={busy}
                />
              </Field>
            </div>
            <div>
              <button type="submit" className="btn btn-primary" disabled={busy}>
                <KeyRound className="size-3.5" aria-hidden />
                {t("telegram.login.saveKeys")}
              </button>
            </div>
          </form>
        )}

        {step === "phone" && (
          <form className="flex flex-col gap-3" onSubmit={submitPhone}>
            <Field
              htmlFor="telegram-login-phone"
              label={t("telegram.login.phone")}
              hint={t("telegram.login.phone.hint")}
            >
              <input
                id="telegram-login-phone"
                className="input num"
                type="tel"
                autoComplete="tel"
                value={phone}
                onChange={(event) => setPhone(event.target.value)}
                disabled={busy}
              />
            </Field>
            <div className="flex items-center gap-2">
              <button type="submit" className="btn btn-primary" disabled={busy || !phone.trim()}>
                {t("telegram.login.sendCode")}
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => void clearApiHash()}
                disabled={busy}
              >
                {t("telegram.login.forgetKeys")}
              </button>
            </div>
          </form>
        )}

        {step === "code" && (
          <form className="flex flex-col gap-3" onSubmit={submitCode}>
            <Field
              htmlFor="telegram-login-code"
              label={t("telegram.login.code")}
              hint={t("telegram.login.code.hint")}
            >
              <input
                id="telegram-login-code"
                className="input num"
                inputMode="numeric"
                autoComplete="one-time-code"
                value={code}
                onChange={(event) => setCode(event.target.value)}
                disabled={busy}
              />
            </Field>
            <div className="flex items-center gap-2">
              <button type="submit" className="btn btn-primary" disabled={busy || !code.trim()}>
                {t("telegram.login.submitCode")}
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => restartLogin()}
                disabled={busy}
              >
                {t("telegram.login.restart")}
              </button>
            </div>
          </form>
        )}

        {step === "password" && (
          <form className="flex flex-col gap-3" onSubmit={submitPassword}>
            <Field
              htmlFor="telegram-login-password"
              label={t("telegram.login.password")}
              hint={t("telegram.login.password.hint")}
            >
              <input
                id="telegram-login-password"
                className="input"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                disabled={busy}
              />
            </Field>
            <div>
              <button
                type="submit"
                className="btn btn-primary"
                disabled={busy || password.length === 0}
              >
                {t("telegram.login.submitPassword")}
              </button>
            </div>
          </form>
        )}

        {step === "done" && (
          <div className="flex flex-col gap-3">
            <p className="flex items-center gap-2 text-[length:var(--text-sm)] text-success">
              <ShieldCheck className="size-4" aria-hidden />
              {t("telegram.login.authorized")}
            </p>
            <div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  restartLogin();
                  onDone?.();
                }}
              >
                {t("telegram.login.done")}
              </button>
            </div>
          </div>
        )}
      </div>
    </Panel>
  );
}
