/**
 * The core of the `test-bootstrap` command: what the arguments ask for, and
 * what to do about it.  It makes no host call.
 *
 *     arguments --> plan() --> Plan --> execute(plan, ports) --> exit status
 *                   (pure)             (only the ports touch the world)
 *
 * The core never ends the program and never prints: it returns a status, and
 * the document (help or version text) for its caller to write.  Ending the
 * process from deep inside would skip whatever checks come after it, and could
 * cut off output still in a pipe (VER38 section 5).
 *
 * Exit status, a closed set (TF01b section 3):
 *
 * | status | meaning                                              |
 * |--------|------------------------------------------------------|
 * | 0      | every test passed, or help or version was asked for  |
 * | 1      | a test failed, or the run could not be made          |
 * | 2      | the command line was wrong                           |
 *
 * The exit status is the only verdict.  What a test run writes comes from the
 * tests themselves and is untrusted: it may hold terminal escapes, `::` CI
 * commands or a forged TAP document, and must not be parsed for a verdict.
 *
 * A test run passes its own status through, so a runner that reports a failure
 * is never turned into success.  A status of 0 is believed only when every file
 * ran a test (verdict.ts).
 */

import { ParseErrors, Parser, SpecLoader } from "@coding-adventures/cli-builder/src/core.js";
import { buildSelfCorpusSuite } from "@coding-adventures/test-bootstrap/corpus";
import { parseFile } from "@coding-adventures/test-bootstrap/tfv";
import { CLI_SPEC } from "./cli_spec.js";
import { PortError } from "./host-ports.js";
import type { Reporter, Sabotage, TapOut, TestRunErrorCode, TestRunner, TextReader } from "./host-ports.js";

export const USAGE_EXIT = 2;
export const FAILURE_EXIT = 1;
/** `host-test-run` max_files. */
export const MAX_TEST_FILES = 1024;

export type Plan =
  | { readonly kind: "usage"; readonly problems: readonly string[] }
  | { readonly kind: "document"; readonly text: string }
  | { readonly kind: "files"; readonly files: readonly string[]; readonly seed: bigint; readonly sabotage: Sabotage }
  | { readonly kind: "self-corpus"; readonly seed: bigint; readonly alwaysPass: boolean };

export interface Ports {
  readonly report: Reporter;
  readonly tap: TapOut;
  /** Granted exactly the plan's files, under `testKey(0)`, `testKey(1)`, ... */
  readonly tests: TestRunner;
  /** Granted the places the self-corpus may be, in the order of their names. */
  readonly corpus: TextReader;
}

export interface Outcome {
  readonly status: number;
  /** Text for standard output, exactly as it is. */
  readonly document?: string;
}

/**
 * The key under which the i-th file is granted.  A key is looked up, never
 * used as a path, so what the user typed cannot reach outside the grant.
 */
export const testKey = (index: number): string => `test/${index}`;

const usage = (...problems: string[]): Plan => ({ kind: "usage", problems });

/** Decide what the command line (without `node` and the script) asks for. */
export function plan(args: readonly string[]): Plan {
  let parsed;
  try {
    const spec = new SpecLoader(JSON.stringify(CLI_SPEC));
    // CLI Builder strips one leading word when it is the program's own name.
    parsed = new Parser(spec, [CLI_SPEC.name, ...args]).parse();
  } catch (error) {
    if (!(error instanceof ParseErrors)) throw error;
    return usage(...error.errors.map((e) => `usage error [${e.errorType}]: ${e.message}`));
  }
  if (!("flags" in parsed)) {
    // Help and version run nothing, so beside anything else they would report
    // success for files that never ran (`failing.ts --help`, `-bh`).
    if (args.length !== 1) return usage("usage error: --help and --version must be the only argument");
    return { kind: "document", text: `${"text" in parsed ? parsed.text : parsed.version}\n` };
  }

  const { flags } = parsed;
  // `--filter` filters nothing yet, and it takes a value: `--filter a.test.ts`
  // would swallow the file and run the self-corpus in its place (CWE-754).
  if (flags["filter"] !== undefined && flags["filter"] !== null) {
    return usage("usage error: --filter is not supported");
  }
  // CLI Builder refuses an empty name, so `test-bootstrap "$UNSET"` is a usage
  // error and cannot quietly turn into the self-corpus run.
  const files = [parsed.arguments["files"] ?? []].flat(2).map(String);
  if (files.length > MAX_TEST_FILES) return usage(`usage error: more than ${MAX_TEST_FILES} test files`);

  // CLI Builder fills in the defaults the spec declares.
  const seedFlag = flags["seed"] as number;
  if (!Number.isSafeInteger(seedFlag) || seedFlag < 0) {
    return usage("usage error: --seed needs a whole number from 0 to 2^53 - 1");
  }
  const seed = BigInt(seedFlag);
  const sabotage = String(flags["sabotage"]);

  // `--` announces files.  None after it means a variable or a pattern came out
  // empty, and running the corpus instead would report success (CWE-754).
  if (files.length === 0 && args.includes("--")) return usage("usage error: -- needs at least one test file");
  // Running only the corpus would report success for files that never ran.
  if (files.length > 0 && flags["self-corpus"] === true) {
    return usage("usage error: --self-corpus takes no test files");
  }
  if (files.length > 0) {
    // Test files understand only `never-pass`.  Running them unsabotaged
    // under another name would claim a check that was not made.
    if (sabotage !== "none" && sabotage !== "never-pass") {
      return usage(`usage error: --sabotage ${sabotage} does not apply to test files; use never-pass`);
    }
    return { kind: "files", files, seed, sabotage: sabotage === "never-pass" ? "NeverPass" : "Off" };
  }
  if (sabotage !== "none" && sabotage !== "always-pass") {
    return usage("usage error: the self-corpus accepts only --sabotage always-pass");
  }
  return { kind: "self-corpus", seed, alwaysPass: sabotage === "always-pass" };
}

/** What to say for each way a run can fail to happen.  No paths from errors. */
function runProblem(code: TestRunErrorCode, files: readonly string[]): string {
  const named = files.join(", ");
  switch (code) {
    case "NOT_FOUND":
      return files.length === 1 ? `test file not found: ${named}` : `test file not found among: ${named}`;
    case "NOT_GRANTED":
      return (
        "usage error: test file refused: name a .js or .ts file (or .cjs, .mjs, .cts, .mts); every part of its " +
        "full path, parent directories included, may hold only A-Z a-z 0-9 . _ - @ + = , ~ and space"
      );
    case "TIMED_OUT":
      return "the test run was stopped: it took too long";
    case "OUTPUT_LIMIT_EXCEEDED":
      return "the test run was stopped: it wrote too much";
    case "NOT_RUN":
      return `no test ran to completion (empty, only skip or todo, or the process was ended early) in: ${named}`;
    default:
      return `the test run failed: ${code}`;
  }
}

async function runFiles(chosen: Extract<Plan, { kind: "files" }>, ports: Ports): Promise<Outcome> {
  const keys = chosen.files.map((_, index) => testKey(index));
  try {
    const result = await ports.tests.run(keys, chosen.seed, chosen.sabotage);
    return { status: result.status };
  } catch (error) {
    if (!(error instanceof PortError)) throw error;
    ports.report.problem(runProblem(error.code as TestRunErrorCode, chosen.files));
    // A refused path is a wrong command line: nothing was started.
    return { status: error.code === "NOT_GRANTED" ? USAGE_EXIT : FAILURE_EXIT };
  }
}

/** The first granted corpus file that exists, or null when none does. */
async function readCorpus(reader: TextReader): Promise<string | null> {
  for (const name of reader.names()) {
    try {
      return await reader.read(name);
    } catch (error) {
      if (!(error instanceof PortError) || error.code !== "NOT_FOUND") throw error;
    }
  }
  return null;
}

async function runSelfCorpus(chosen: Extract<Plan, { kind: "self-corpus" }>, ports: Ports): Promise<Outcome> {
  const content = await readCorpus(ports.corpus);
  if (content === null) {
    ports.report.problem("test-bootstrap-v1/cases.tfv could not be found");
    return { status: FAILURE_EXIT };
  }
  const records = parseFile(content);
  // A suite of no tests passes, which would make a truncated corpus a success.
  if (records.length === 0) {
    ports.report.problem("the self-corpus holds no cases");
    return { status: FAILURE_EXIT };
  }
  const summary = await buildSelfCorpusSuite(records).run({
    seed: chosen.seed,
    sabotage: chosen.alwaysPass,
    tap: ports.tap,
    report: ports.report,
  });
  return { status: summary.exitCode };
}

/** Carry a plan out through the ports and say how the program should end. */
export async function execute(chosen: Plan, ports: Ports): Promise<Outcome> {
  switch (chosen.kind) {
    case "usage":
      for (const problem of chosen.problems) ports.report.problem(problem);
      return { status: USAGE_EXIT };
    case "document":
      return { status: 0, document: chosen.text };
    case "files":
      return runFiles(chosen, ports);
    case "self-corpus":
      return runSelfCorpus(chosen, ports);
  }
}
