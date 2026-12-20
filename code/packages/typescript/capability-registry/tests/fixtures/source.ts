/** Owned finite-mode sources: explicit DI, never imported-function replacement. */
import type { TrustedSnapshotSource } from "../../src/internal.js";

export type Mode = "normal" | "short" | "denied" | "interrupted" | "unsupported" | "io"
  | "throw" | "reject" | "no-progress" | "oversize" | "wrong-bytes" | "wrong-eof"
  | "malformed" | "getter" | "cleanup-io" | "cleanup-malformed" | "hold-read" | "hold-cleanup";

export function controlled(mode: Mode) {
  const calls = { reads: [] as { cursor: number; requested: number }[], cleanup: 0, getters: 0 };
  const reads: (() => void)[] = [], cleanups: (() => void)[] = [];
  function factory(snapshot: Uint8Array): TrustedSnapshotSource {
    function data(cursor: number, requested: number) {
      const length = Math.min(requested, mode === "short" ? 2 : requested, snapshot.length - cursor);
      return { kind: "data", bytes: snapshot.slice(cursor, cursor + length), eof: cursor + length === snapshot.length };
    }
    return {
      newReader() {
        return {
          read(cursor, requested) {
            calls.reads.push({ cursor, requested });
            if (mode === "throw") throw new Error("fixture source exception");
            if (mode === "reject") return Promise.reject(new Error("fixture source rejection"));
            if (mode === "hold-read") return new Promise(resolve => reads.push(() => resolve(data(cursor, requested))));
            if (mode === "denied") return Promise.resolve({ kind: "error", error: "Denied" });
            if (mode === "interrupted") return Promise.resolve({ kind: "error", error: "Interrupted" });
            if (mode === "unsupported") return Promise.resolve({ kind: "error", error: "Unsupported" });
            if (mode === "io") return Promise.resolve({ kind: "error", error: "Io" });
            if (mode === "no-progress") return Promise.resolve({ kind: "data", bytes: new Uint8Array(), eof: false });
            if (mode === "oversize") return Promise.resolve({ kind: "data", bytes: new Uint8Array(requested + 1), eof: false });
            if (mode === "wrong-bytes") return Promise.resolve({ kind: "data", bytes: new Uint8Array([255]), eof: false });
            if (mode === "wrong-eof") return Promise.resolve({ kind: "data", bytes: snapshot.slice(cursor, cursor + 1), eof: true });
            if (mode === "malformed") return Promise.resolve({ kind: "error", error: "Other" });
            if (mode === "getter") return Promise.resolve({
              get kind() { calls.getters++; throw new Error("fixture result getter"); },
              bytes: new Uint8Array(), eof: true,
            });
            return Promise.resolve(data(cursor, requested));
          },
          close() {
            calls.cleanup++;
            if (mode === "cleanup-io") return Promise.reject(new Error("fixture cleanup"));
            if (mode === "cleanup-malformed") return Promise.resolve({ kind: "closed", extra: true });
            if (mode === "hold-cleanup") return new Promise(resolve => cleanups.push(() => resolve({ kind: "closed" })));
            return Promise.resolve({ kind: "closed" });
          },
        };
      },
    };
  }
  return { factory, calls,
    releaseReads() { for (const release of reads.splice(0)) release(); },
    releaseCleanup() { for (const release of cleanups.splice(0)) release(); } };
}
