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
 * Before anything runs, three checks close the ways around the measurement:
 *
 *   1. no file in src/ may mention "node:coverage", the comment that tells Node
 *      to leave code out of the report;
 *   2. the unmeasured src/index.ts may hold only comments and re-exports;
 *   3. the test files in tests/ must be exactly the ones listed below, so a
 *      new one cannot sit there without ever running.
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

// The unit test files, relative to tests/.  Adding or removing a test file
// means editing this list; check 3 below fails until you do.
const EXPECTED_TESTS = ["hostile_headers.test.ts", "lz77.test.ts"];

// Every file below a directory, as sorted "/"-separated paths relative to it.
const filesUnder = (directory) =>
  readdirSync(resolve(root, directory), { recursive: true, withFileTypes: true })
    .filter((entry) => !entry.isDirectory())
    .map((entry) => relative(resolve(root, directory), resolve(entry.parentPath, entry.name)))
    .map((name) => name.replaceAll("\\", "/"))
    .sort();

function fail(problems) {
  for (const problem of problems) console.error(`coverage gate FAILED: ${problem}`);
  process.exit(1);
}

const sources = filesUnder("src");
const tests = filesUnder("tests").filter((name) => name.endsWith(".test.ts"));
const blocked = [];

// Check 1: no coverage-suppressing comments.  A plain substring search is
// deliberately blunt: there is no reason for the text to appear in src/ at all.
for (const name of sources) {
  if (readFileSync(resolve(root, "src", name), "utf8").includes("node:coverage")) {
    blocked.push(`src/${name}: "node:coverage" comments are not allowed`);
  }
}

// Check 2: src/index.ts is re-export only.  We read it from the start, one
// piece at a time, and every piece must be one of these three:
//
//   white space,  a comment,  or  export [type] * | * as N | { ... } from "m"
//
// Braces may not contain "/", so no comment can hide inside them and make us
// disagree with the compiler about where code begins.  Anything else, however
// harmless it looks, is rejected.
const ALLOWED = [
  /\s+/y,
  /\/\/[^\n\r\u2028\u2029]*/y,
  /\/\*[\s\S]*?\*\//y,
  /export(?:\s+type)?\s*(?:\*(?:\s+as\s+[A-Za-z_$][\w$]*)?|\{[^{}/]*\})\s*from\s*(?:"[^"\\\n\r]*"|'[^'\\\n\r]*')[ \t]*;?/y,
];
const index = readFileSync(resolve(root, "src/index.ts"), "utf8");
for (let at = 0; at < index.length; ) {
  const match = ALLOWED.map((pattern) => {
    pattern.lastIndex = at;
    return pattern.exec(index);
  }).find(Boolean);
  if (!match) {
    const number = index.slice(0, at).split("\n").length;
    const text = index.slice(at).split("\n", 1)[0];
    blocked.push(`src/index.ts:${number}: only comments and "export ... from" are allowed: ${text}`);
    break;
  }
  at += match[0].length;
}

// Check 3: the directory and the list must agree, in both directions.
for (const name of tests.filter((name) => !EXPECTED_TESTS.includes(name))) {
  blocked.push(`tests/${name}: not in EXPECTED_TESTS, so it would never run`);
}
for (const name of EXPECTED_TESTS.filter((name) => !tests.includes(name))) {
  blocked.push(`tests/${name}: listed in EXPECTED_TESTS but missing`);
}

if (blocked.length > 0) fail(blocked);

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
    // Compiled from the directory listing that check 3 has just verified.
    ...tests.map((name) => `dist-test/tests/${name.replace(/\.ts$/, ".js")}`),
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

const required = sources
  .map((name) => `src/${name}`)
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

if (problems.length > 0) fail(problems);
