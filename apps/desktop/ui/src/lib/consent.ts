/**
 * Bumped whenever what homedeck does on this computer changes in a way the user should
 * agree to again — a new module that reads something new, a new network path. Accepting
 * records this number; any stored number lower than it shows the gate again.
 */
export const CONSENT_VERSION = 4;

export function needsConsent(acceptedVersion: number | null | undefined): boolean {
  if (typeof acceptedVersion !== "number" || !Number.isFinite(acceptedVersion)) return true;
  return acceptedVersion < CONSENT_VERSION;
}
