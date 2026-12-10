import { resetTranscribeCompare, useTranscribeCompare } from "./compare";
import { resetTranscribeRun, useTranscribeRun } from "./run";
import { resetTranscribeSetup } from "./setup";
import { resetTranscribeUpdates, useTranscribeUpdates } from "./updates";

/** The backend runs one transcription, comparison or update at a time. */
export function useTranscribeBusy(): boolean {
  const running = useTranscribeRun((state) => state.phase === "running");
  const comparing = useTranscribeCompare((state) => state.running);
  const updating = useTranscribeUpdates((state) => state.applying);
  return running || comparing || updating;
}

export function resetAllTranscribe(): void {
  resetTranscribeSetup();
  resetTranscribeRun();
  resetTranscribeUpdates();
  resetTranscribeCompare();
}
