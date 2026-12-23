/**
 * The coverage gate for lz77: at least 95% of lines AND 95% of branches.
 *
 * Node does the measuring (`--experimental-test-coverage`) and owns the two
 * threshold flags.  This script exists because those flags alone can pass
 * without measuring anything:
 *
 *   - if no source file matches the include/exclude patterns, or no test ever
 *     loads one, the report is EMPTY, and an empty report is "100%", exit 0;
 *   - the thresholds apply to the total over all files, so one well covered
 *     file can hide a poorly covered one.
 *
 * So after Node has passed we read its machine-readable (lcov) report and
 * require, for every file in src/, a record that measured something and meets
 * both thresholds on its own.  A missing record is a failure, never a pass.
 *
 * The one exception is src/index.ts, which only re-exports lz77.ts and is not
 * loaded by the unit tests.
 *
 * Run it after `tsc -p tsconfig.test.json`; the source maps that compile writes
 * are what let the report name `src/lz77.ts` rather than the compiled file.
 */
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const MINIMUM = 95;
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const report = resolve(root, "dist-test/coverage.lcov");

// A report left over from an earlier run must not be able to satisfy this one.
rmSync(report, { force: true });

// No shell is involved, so the globs reach Node exactly as written.
const run = spawnSync(
  process.execPath,
  [
    "--enable-source-maps",
    "--experimental-test-coverage",
    `--test-coverage-lines=${MINIMUM}`,
    `--test-coverage-branches=${MINIMUM}`,
    // Measure the package's own sources: not test-bootstrap (../), not tests.
    "--test-coverage-exclude=../**",
    "--test-coverage-exclude=tests/**",
    "--test-coverage-exclude=dist-test/tests/**",
    "--test",
    "--test-reporter=tap",
    "--test-reporter-destination=stdout",
    "--test-reporter=lcov",
    `--test-reporter-destination=${report}`,
    "dist-test/tests/lz77.test.js",
    "dist-test/tests/hostile_headers.test.js",
  ],
  { cwd: root, stdio: "inherit" },
);
// A failing test or an unmet threshold (or a signal, status null) ends here.
if (run.status !== 0) process.exit(run.status ?? 1);

// lcov is a list of records: "SF:<file>", "KEY:<number>" lines, then
// "end_of_record".  LF/LH are lines found/hit, BRF/BRH branches found/hit.
const measured = new Map();
let current;
for (const line of readFileSync(report, "utf8").split(/\r?\n/)) {
  const at = line.indexOf(":");
  const key = line.slice(0, at);
  const value = line.slice(at + 1);
  if (key === "SF") {
    current = {};
    measured.set(relative(root, resolve(root, value)).replaceAll("\\", "/"), current);
  } else if (current && ["LF", "LH", "BRF", "BRH"].includes(key)) {
    current[key] = Number(value);
  }
}

const required = readdirSync(resolve(root, "src"), { recursive: true })
  .map((name) => `src/${name.replaceAll("\\", "/")}`)
  .filter((name) => name.endsWith(".ts") && name !== "src/index.ts");

const problems = required.length === 0 ? ["no source files found under src/"] : [];
for (const file of required) {
  const record = measured.get(file);
  if (!record) {
    problems.push(`${file}: not in the coverage report`);
    continue;
  }
  for (const [kind, hit, found] of [
    ["line", record.LH, record.LF],
    ["branch", record.BRH, record.BRF],
  ]) {
    // `!(found > 0)` also catches a missing (undefined) count.
    const percent = (100 * hit) / found;
    if (!(found > 0) || !(percent >= MINIMUM)) {
      problems.push(`${file}: ${kind} coverage ${hit}/${found} is below ${MINIMUM}%`);
    } else {
      console.log(`coverage gate: ${file} ${kind} ${hit}/${found} (${percent.toFixed(2)}%)`);
    }
  }
}

if (problems.length > 0) {
  for (const problem of problems) console.error(`coverage gate FAILED: ${problem}`);
  process.exit(1);
}
