/**
 * coverage-guard.mjs — refuse a coverage report that left a source file out.
 *
 * Node's thresholds have two blind spots. If `--test-coverage-include` matches
 * no file, the empty report counts as "100 %". And a source file that nothing
 * imports is never loaded, so it is not listed at all, not even as 0 %. A
 * missing check must never read as a pass.
 *
 * Node also applies its percentages to the total only, so one badly covered
 * file can hide behind the others. Every file must meet them on its own.
 *
 * This is a second test reporter. A reporter is just a function that reads the
 * runner's events; the `test:coverage` event carries the list of measured
 * files. We compare that list with the package's own hand-written source list
 * (the "files" of its tsconfig.json, checked against `src/` by the package's
 * BUILD) and throw if any is missing, which fails the run.
 *
 * It makes no host call: the list arrives as a JSON module import, and Node
 * does the writing of whatever this yields.
 */
import packageConfig from "../../../../packages/typescript/state-machine/tsconfig.json" with { type: "json" };

const SOURCE_DIRECTORY = "/packages/typescript/state-machine/src/";

/**
 * Files that may be absent from the report, each with its reason. Keep it
 * short: an entry here is a file nothing measures.
 */
const DECLARATION_ONLY = {};

/** What every source file must reach by itself, lines and branches alike. */
const MINIMUM_PERCENT = 95;

/** The declared sources, as paths relative to `src/`. `.d.ts` files hold no code. */
function sourceFiles() {
  return (packageConfig.files ?? [])
    .map((path) => path.slice("src/".length))
    .filter((path) => !/\.d\.[cm]?ts$/.test(path));
}

export default async function* coverageGuard(events) {
  let measured = null;
  for await (const event of events) {
    if (event.type === "test:coverage") {
      // Windows paths use back-slashes; compare with forward slashes only.
      measured = event.data.summary.files.map((file) => ({
        ...file,
        path: file.path.replaceAll("\\", "/"),
      }));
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
  const missing = expected.filter(
    (name) => !measured.some((file) => file.path.endsWith(SOURCE_DIRECTORY + name)),
  );
  if (missing.length > 0) {
    throw new Error(`coverage guard: not measured: ${missing.join(", ")}`);
  }
  // A figure that is absent is not at least 95 either, so it fails too.
  const short = expected.filter((name) => {
    const file = measured.find((entry) => entry.path.endsWith(SOURCE_DIRECTORY + name));
    return !(
      file.coveredLinePercent >= MINIMUM_PERCENT &&
      file.coveredBranchPercent >= MINIMUM_PERCENT
    );
  });
  if (short.length > 0) {
    throw new Error(
      `coverage guard: under ${MINIMUM_PERCENT} % of lines or branches: ${short.join(", ")}`,
    );
  }
  yield `# coverage guard: all ${expected.length} package source files were measured, ` +
    `each at ${MINIMUM_PERCENT} % or more\n`;
}
