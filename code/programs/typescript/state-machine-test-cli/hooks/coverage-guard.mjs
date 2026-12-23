/**
 * coverage-guard.mjs — refuse a coverage report that measured nothing.
 *
 * Node's thresholds have a blind spot. If `--test-coverage-include` matches no
 * file (a typo, a moved package), the report is empty, an empty report counts
 * as "100 %", and the run passes. A missing check must never read as a pass.
 *
 * This is a second test reporter. A reporter is just a function that reads the
 * runner's events; the `test:coverage` event carries the list of measured
 * files. We require every source file of the package to be on that list, and
 * throw otherwise, which fails the run. It touches no console, process or file
 * system: Node does the writing of whatever it yields.
 *
 * Adding a source file to the package? Add it here too.
 */
const SOURCE_DIRECTORY = "/packages/typescript/state-machine/src/";

const EXPECTED = [
  "dfa.ts",
  "index.ts",
  "minimize.ts",
  "modal.ts",
  "nfa.ts",
  "pda.ts",
  "types.ts",
];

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
  const missing = EXPECTED.filter(
    (name) => !measured.some((path) => path.endsWith(SOURCE_DIRECTORY + name)),
  );
  if (missing.length > 0) {
    throw new Error(`coverage guard: not measured: ${missing.join(", ")}`);
  }
  yield `# coverage guard: all ${EXPECTED.length} package source files were measured\n`;
}
