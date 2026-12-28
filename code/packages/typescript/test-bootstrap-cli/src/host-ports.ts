/**
 * The host services this package asks for, as interfaces only.
 *
 * A program that can call `fs.readFileSync` or `spawnSync` can do anything the
 * process can do.  The core of this CLI (cli.ts) is given four small objects
 * instead.  Think of a hotel key card: it opens one room, not the building.
 *
 * | port       | what its holder can do                              |
 * |------------|------------------------------------------------------|
 * | TapOut     | write typed TAP records; never a raw line            |
 * | Reporter   | add one escaped, prefixed diagnostic line            |
 * | TextReader | read files fixed in advance, by key                  |
 * | TestRunner | run test files fixed in advance, under one program   |
 *
 * These are hand-written mirrors of the Warrant contracts under
 * `code/specs/contracts/` (VER38 section 6.1).  They are in this package, and
 * not imported from a `*-contracts` package, because contract test kits run on
 * test-bootstrap: the runner and everything in its closure must not depend on
 * the thing it is used to test (KILN22 P27).  To be replaced by generated code.
 *
 * Gaps against the contracts: no `grant` or capability descriptor exists in the
 * types; where a contract says `Result<T, E>` the method returns `T` and throws
 * `E`; `Key` and `Text` are both `string`.
 *
 * Errors carry a code and nothing else.  No path, no file content and no
 * operating-system message travels in them (CWE-209).
 */

// warrant: host-tap-out
// warrant-sha256: cf08891fd77781c02d1f895dc7399b5110f848ec22d1b9e24c0fb651e624738f
export type BailReason = "InvalidTestId" | "DuplicateTestId" | "InvalidFailureId";
export type TapOutErrorCode = "WRITE_FAILED";
export interface TapOut {
  header(lane: string, seed: bigint): void;
  plan(total: number): void;
  ok(number: number, id: string): void;
  notOk(number: number, id: string, failureId: string, message: string): void;
  bail(reason: BailReason, id: string | null): void;
}

// warrant: host-report
// warrant-sha256: 498985eaaacf492fbf070c218e89b52f78e0370eb334008bbc63ae89752d1372
export type ReportErrorCode = "WRITE_FAILED" | "INVALID_LIMIT";
export interface Reporter {
  info(line: string): void;
  problem(line: string): void;
  limited(budget: number): Reporter;
}

// warrant: host-text-read
// warrant-sha256: e5c8e3f7b6f69f8537692464ae1faed80396b02f96b1e2ab14c7bb12e686c6c0
export type TextReadErrorCode =
  | "NOT_GRANTED"
  | "NOT_FOUND"
  | "NOT_REGULAR_FILE"
  | "TOO_LARGE"
  | "NOT_UTF8"
  | "READ_FAILED";
export interface TextReader {
  read(name: string): Promise<string>;
  names(): readonly string[];
  narrow(wanted: readonly string[]): TextReader;
}

// warrant: host-test-run
// warrant-sha256: ccd801843317537735eaf8eff2eb51c4c1fd0f357423201ac1a0c3148bdc20e4
export type Sabotage = "Off" | "NeverPass";
export interface TestRunResult {
  readonly status: number;
  readonly tap: Uint8Array;
  readonly lcov: Uint8Array | null;
}
export type TestRunErrorCode =
  | "NOT_GRANTED"
  | "NO_FILES"
  | "NOT_FOUND"
  | "START_FAILED"
  | "TIMED_OUT"
  | "OUTPUT_LIMIT_EXCEEDED"
  | "KILLED"
  | "RESULT_UNREADABLE"
  | "NOT_RUN";
export interface TestRunner {
  run(files: readonly string[], seed: bigint, sabotage: Sabotage): Promise<TestRunResult>;
  narrow(files: readonly string[]): TestRunner;
}

/** The one shape every port error has: a code from the closed list above. */
export class PortError<Code extends string> extends Error {
  readonly code: Code;

  constructor(code: Code) {
    super(code);
    this.name = "PortError";
    this.code = code;
  }
}
Object.freeze(PortError.prototype);
Object.freeze(PortError);
