/**
 * Hand-written mirror of the planned `code/specs/contracts/host-*` Warrant
 * contracts (VER38); to be replaced by generated interfaces.
 *
 * The library names the host services it needs and receives them from its
 * caller.  It builds none of them.
 */

/** Where a run writes.  Each call is one line, without its newline. */
export interface HostReport {
  /** One line of the TAP report. */
  info(line: string): void;
  /** One diagnostic that is not part of the report. */
  problem(line: string): void;
}
