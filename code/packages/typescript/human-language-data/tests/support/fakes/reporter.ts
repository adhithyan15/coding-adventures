/**
 * A recording `Reporter` (HLD01 section 4.4) with one scripted fault: a broken
 * pipe. It writes nowhere; tests read back exactly what the core wrote.
 */
import type { Reporter } from "../../../src/ports.js";

export interface RecordingReporter extends Reporter {
  /** Every write in order, so interleaving of out and err can be asserted. */
  readonly writes: readonly { stream: "out" | "err"; text: string }[];
  /** All text written to one stream, joined with nothing added. */
  text(stream: "out" | "err"): string;
}

/** `brokenPipe` lists the streams whose writes throw `EPIPE`. */
export function fakeReporter(
  faults: { brokenPipe?: readonly ("out" | "err")[] } = {},
): RecordingReporter {
  const writes: { stream: "out" | "err"; text: string }[] = [];
  const write = (stream: "out" | "err", text: string): void => {
    if (faults.brokenPipe?.includes(stream)) {
      throw Object.assign(new Error(`fake ${stream}: broken pipe`), { code: "EPIPE" });
    }
    writes.push({ stream, text });
  };
  return {
    writes,
    out: (text) => write("out", text),
    err: (text) => write("err", text),
    text: (stream) =>
      writes.filter((w) => w.stream === stream).map((w) => w.text).join(""),
  };
}
