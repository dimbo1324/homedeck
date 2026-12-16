import { beforeEach, describe, expect, it } from "vitest";

import { guarded } from "./guarded";
import { useToasts } from "./toasts";

beforeEach(() => useToasts.setState({ items: [] }));

describe("an action guarded by a busy flag", () => {
  it("is busy only while it runs and hands back its result", async () => {
    const seen: boolean[] = [];
    const result = await guarded(
      (busy) => seen.push(busy),
      "knowledge.notes.failed",
      () => Promise.resolve(7),
    );
    expect(result).toBe(7);
    expect(seen).toEqual([true, false]);
    expect(useToasts.getState().items).toHaveLength(0);
  });

  it("turns a failure into one danger toast and null, and is not busy afterwards", async () => {
    const seen: boolean[] = [];
    const result = await guarded(
      (busy) => seen.push(busy),
      "knowledge.notes.failed",
      () => Promise.reject(new Error("boom")),
    );
    expect(result).toBeNull();
    expect(seen).toEqual([true, false]);
    expect(useToasts.getState().items.map((toast) => toast.tone)).toEqual(["danger"]);
  });
});
