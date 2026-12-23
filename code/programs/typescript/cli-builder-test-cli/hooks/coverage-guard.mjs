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
 * files. We compare that list with the source files that are *on disk* and
 * throw if any is missing, which fails the run.
 *
 * Its one host call is listing the package's `src/` directory. It reads no
 * file contents and touches no console or process: Node does the writing of
 * whatever it yields.
 */
import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const SOURCE_DIRECTORY = "/packages/typescript/cli-builder/src/";

/** The same directory on disk, found relative to this hook. */
const SOURCE_ROOT = fileURLToPath(new URL("../../../../packages/typescript/cli-builder/src/", import.meta.url));

/**
 * Files that may be absent from the report, each with its reason. Keep it
 * short: an entry here is a file nothing measures.
 */
const DECLARATION_ONLY = {
  "types.ts": "type declarations only; nothing to load or to measure",
};

/** Anything Node could run. `.d.ts` files hold no code, only declarations. */
function isSource(path) {
  return /\.[cm]?[jt]sx?$/.test(path) && !/\.d\.[cm]?ts$/.test(path);
}

/** Every source file under `src/`, as `/`-separated paths relative to it. */
function sourceFiles() {
  return readdirSync(SOURCE_ROOT, { recursive: true })
    .map((path) => path.replaceAll("\\", "/"))
    .filter(isSource)
    .sort();
}

export default async function* coverageGuard(events) {
  let measured = null;
  for await (const event of events) {
    if (event.type === "test:coverage") {
      // Windows paths use back-slashes; compare with forward slashes only.
      measured = event.data.summary.files.map((file) => file.path.replaceAll("\\", "/"));
    }
  }
  if (measured === null) {
    throw new Error("coverage guard: the run produced no coverage report");
  }
  const present = sourceFiles();
  const stale = Object.keys(DECLARATION_ONLY).filter((name) => !present.includes(name));
  if (stale.length > 0) {
    throw new Error(`coverage guard: excluded but not there: ${stale.join(", ")}`);
  }
  const expected = present.filter((name) => !Object.hasOwn(DECLARATION_ONLY, name));
  if (expected.length === 0) {
    throw new Error(`coverage guard: no source files found in ${SOURCE_ROOT}`);
  }
  const missing = expected.filter(
    (name) => !measured.some((path) => path.endsWith(SOURCE_DIRECTORY + name)),
  );
  if (missing.length > 0) {
    throw new Error(`coverage guard: not measured: ${missing.join(", ")}`);
  }
  yield `# coverage guard: all ${expected.length} package source files were measured\n`;
}
