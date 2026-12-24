/**
 * Hand-written mirror of the planned `code/specs/contracts/host-*` Warrant
 * contracts (VER38); to be replaced by generated interfaces.
 *
 * The library names the host services it needs and receives them from its
 * caller.  It builds none of them.
 *
 * Gaps against the contracts, to close when the interfaces are generated:
 *   - no `grant sink: stream` or capability descriptor;
 *   - operations return nothing; a failed write throws whatever the sink throws
 *     instead of returning `Result<Unit, TapOutError | ReportError>`;
 *   - `HostReport` has no `limited`, and the prefixing, escaping and line limits
 *     of `host-report` are left to the implementation (the CLI's do none);
 *   - `message` in `notOk` may hold the text the contract calls `<json>`, but
 *     nothing here limits its length.
 */

/** Why a run stopped before finishing (`host-tap-out` `BailReason`). */
export type BailReason = "InvalidTestId" | "DuplicateTestId" | "InvalidFailureId";

/**
 * A TAP 14 report, one typed record at a time (`host-tap-out`).  No operation
 * takes a line: the implementation builds the text, so an id or a message cannot
 * forge a test point.  `tapText` in tap-out.ts is that text.
 */
export interface HostTapOut {
  header(lane: string, seed: bigint): void;
  plan(total: number): void;
  ok(number: number, id: string): void;
  notOk(number: number, id: string, failureId: string, message: string): void;
  /** `id` is absent for `InvalidFailureId`. */
  bail(reason: BailReason, id: string | null): void;
}

/** Diagnostics that are NOT part of a report (`host-report`). */
export interface HostReport {
  info(line: string): void;
  problem(line: string): void;
}
