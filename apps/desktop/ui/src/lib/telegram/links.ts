import { openTelegramLink } from "@/api/client";
import { copyText } from "@/lib/clipboard";
import { pushToast, reportError } from "@/store/toasts";

/** Opens a link to a message; the backend refuses everything but a message on t.me. */
export function openLink(link: string): void {
  void openTelegramLink(link).catch((error: unknown) =>
    reportError("telegram.search.linkFailed", error),
  );
}

export async function copyLink(link: string): Promise<void> {
  if (await copyText(link)) pushToast("success", "telegram.search.linkCopied");
}
