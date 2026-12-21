/**
 * Explicit trusted composition, permanently memory/sim origin. This constructor
 * cannot certify the program's catalog/requirement/policy choice. The future
 * fixed generated context must bind that decision and deny library mint imports.
 */
import { createTrustedSnapshotIssuer, type MemorySnapshotIssuer } from "./internal.js";
import { refuse } from "./errors.js";

export function createMemorySnapshotIssuer(snapshotBytes: Uint8Array, resourceLabel: string,
  readBytes: number, reservedBytes: number, readAttempts: number): MemorySnapshotIssuer {
  if (arguments.length !== 5) refuse("InvalidRequest");
  return createTrustedSnapshotIssuer(snapshotBytes, resourceLabel, readBytes, reservedBytes, readAttempts,
    snapshot => ({
      newReader() {
        return {
          read(cursor, requested) {
            const end = Math.min(cursor + requested, snapshot.length);
            return Promise.resolve({ kind: "data", bytes: snapshot.slice(cursor, end), eof: end === snapshot.length });
          },
          close() { return Promise.resolve({ kind: "closed" }); },
        };
      },
    }));
}
Object.freeze(createMemorySnapshotIssuer);

/** Trusted once-only pairing; creating a context alone grants no authority. */
export { registerSnapshotContext } from "./internal.js";
