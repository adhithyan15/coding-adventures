/**
 * coverage-guard.mjs — refuse a coverage report that left a source file out.
 *
 * Node's thresholds have two blind spots. If `--test-coverage-include` matches
 * no file, the empty report counts as "100 %". And a source file that nothing
 * imports is never loaded, so it is not listed at all, not even as 0 %. A
 * missing check must never read as a pass.
 *
 * This is a second test reporter. A reporter is just a function that reads the
 * runner's events; the `test:coverage` event carries the list of measured
 * files. We compare that list with the package's own hand-written source list
 * (the "files" of its tsconfig.json, checked against `src/` by the package's
 * BUILD) and throw if any is missing, which fails the run.
 *
 * It also holds **each file** to 95 % of lines and 95 % of branches. Node's own
 * thresholds look only at the totals, where a large well-tested file hides a
 * small untested one. The judgement is the pure function `coverageProblems`,
 * which tests/coverage-guard.test.ts drives with made-up reports.
 *
 * It makes no host call: the list arrives as a JSON module import, and Node
 * does the writing of whatever this yields.
 */
import packageConfig from "../../../../packages/typescript/cli-builder/tsconfig.json" with { type: "json" };

const SOURCE_DIRECTORY = "/packages/typescript/cli-builder/src/";

/** The least share of lines, and of branches, each source file must reach. */
const PER_FILE_PERCENT = 95;

/**
 * Files that may be absent from the report, each with its reason. Keep it
 * short: an entry here is a file nothing measures.
 */
const DECLARATION_ONLY = {
  "types.ts": "type declarations only; nothing to load or to measure",
};

/** The declared sources, as paths relative to `src/`. `.d.ts` files hold no code. */
function sourceFiles() {
  return (packageConfig.files ?? [])
    .map((path) => path.slice("src/".length))
    .filter((path) => !/\.d\.[cm]?ts$/.test(path));
}

/**
 * Judge a coverage summary against the expected sources.
 *
 * @param {Array<{path: string, coveredLinePercent: number, coveredBranchPercent: number}>} files
 *   the measured files, as Node's `test:coverage` event lists them
 * @param {string[]} expected  source paths relative to `src/`
 * @returns {string[]} one line per problem; empty when all is well
 */
export function coverageProblems(files, expected) {
  const problems = [];
  for (const name of expected) {
    // Windows paths use back-slashes; compare with forward slashes only.
    const file = files.find((f) =>
      f.path.replaceAll("\\", "/").endsWith(SOURCE_DIRECTORY + name),
    );
    if (file === undefined) {
      problems.push(`not measured: ${name}`);
      continue;
    }
    for (const [what, percent] of [
      ["lines", file.coveredLinePercent],
      ["branches", file.coveredBranchPercent],
    ]) {
      // `!(a >= b)`, so that a missing number fails instead of passing.
      if (!(percent >= PER_FILE_PERCENT)) {
        problems.push(`${name}: ${what} ${percent?.toFixed(2)}% is below ${PER_FILE_PERCENT}%`);
      }
    }
  }
  return problems;
}

export default async function* coverageGuard(events) {
  let measured = null;
  for await (const event of events) {
    if (event.type === "test:coverage") {
      measured = event.data.summary.files;
    }
  }
  if (measured === null) {
    throw new Error("coverage guard: the run produced no coverage report");
  }
  const present = sourceFiles();
  const stale = Object.keys(DECLARATION_ONLY).filter((name) => !present.includes(name));
  if (stale.length > 0) {
    throw new Error(`coverage guard: excluded but not listed: ${stale.join(", ")}`);
  }
  const expected = present.filter((name) => !Object.hasOwn(DECLARATION_ONLY, name));
  if (expected.length === 0) {
    throw new Error(`coverage guard: the package's source list is empty`);
  }
  const problems = coverageProblems(measured, expected);
  if (problems.length > 0) {
    throw new Error(`coverage guard: ${problems.join("; ")}`);
  }
  yield `# coverage guard: all ${expected.length} package source files were measured, ` +
    `each at ${PER_FILE_PERCENT}% lines and branches or more\n`;
}
