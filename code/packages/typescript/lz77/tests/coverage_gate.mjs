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
 *   1. src/ may hold only directories and regular .ts files (no symlinks, no
 *      .mts, .cts, .tsx or .js that the per-file rule would not look at), and
 *      no file may use a comment that hides code from coverage or from the
 *      type checker;
 *   2. the unmeasured src/index.ts may hold only comments and re-exports;
 *   3. the test files in tests/ must be exactly the ones listed below, so a
 *      new one cannot sit there without ever running.
 *
 * And after Node has passed, one check that the tests really ran.  Node exits
 * 0 when a test calls process.exit(0) half way through a file, and when tests
 * are marked skip or todo.  So the TAP report must show no failed, cancelled,
 * skipped or todo test, and the names of the passing tests must be exactly
 * those in tests/expected-tests.txt.  After adding, renaming or removing a
 * test, edit that file: one "describe \u203a it" path per line, as TAP writes it.
 *
 * Run it after `tsc -p tsconfig.test.json`; the source maps that compile writes
 * are what let the report name `src/lz77.ts` rather than the compiled file.
 */
import { spawnSync } from "node:child_process";
import { lstatSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const MINIMUM = 95;
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const report = resolve(root, "dist-test/coverage.lcov");
const tapReport = resolve(root, "dist-test/tests.tap");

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

const tests = filesUnder("tests").filter((name) => name.endsWith(".test.ts"));
const blocked = [];

// Check 1a: walk src/ with lstat, so a symlink is seen as a symlink and is
// never followed.  Only real directories and regular .ts files are accepted.
const sources = [];
function walk(path) {
  const stat = lstatSync(resolve(root, path));
  if (stat.isDirectory()) {
    for (const name of readdirSync(resolve(root, path)).sort()) walk(`${path}/${name}`);
  } else if (stat.isFile() && path.endsWith(".ts")) {
    sources.push(path);
  } else {
    const what = stat.isSymbolicLink() ? "a symlink" : "not a regular .ts file";
    blocked.push(`${path}: ${what}; only directories and .ts files are allowed in src/`);
  }
}
walk("src");

// Check 1b: no suppressing comments.  A plain substring search is deliberately
// blunt: there is no reason for these texts to appear in src/ at all.
// TypeScript reads its "@ts-" comments in any letter case (// @TS-NOCHECK
// works), so those are matched against the lower-cased text.  Node's
// "node:coverage" is matched as written.
const FORBIDDEN = ["node:coverage", "@ts-ignore", "@ts-nocheck", "@ts-expect-error"];
for (const file of sources) {
  const text = readFileSync(resolve(root, file), "utf8");
  for (const word of FORBIDDEN.filter((word) =>
    (word.startsWith("@ts-") ? text.toLowerCase() : text).includes(word),
  )) {
    blocked.push(`${file}: "${word}" is not allowed`);
  }
}

// Check 2: src/index.ts is re-export only.  We read it from the start, one
// piece at a time, and every piece must be one of these three:
//
//   white space,  a comment,  or  export [type] * | * as N | { ... } from "m"
//
// Braces may not contain "/" or a quote, so neither a comment nor a quoted
// export name can hide inside them and make us disagree with the compiler about
// where code begins.  Anything else, however
// harmless it looks, is rejected.
const ALLOWED = [
  /\s+/y,
  /\/\/[^\n\r\u2028\u2029]*/y,
  /\/\*[\s\S]*?\*\//y,
  /export(?:\s+type)?\s*(?:\*(?:\s+as\s+[A-Za-z_$][\w$]*)?|\{[^{}/"']*\})\s*from\s*(?:"[^"\\\n\r]*"|'[^'\\\n\r]*')[ \t]*;?/y,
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
rmSync(tapReport, { force: true });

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
    "--test-reporter=tap",
    `--test-reporter-destination=${tapReport}`,
    // Compiled from the directory listing that check 3 has just verified.
    ...tests.map((name) => `dist-test/tests/${name.replace(/\.ts$/, ".js")}`),
  ],
  { cwd: root, stdio: "inherit" },
);
// A failing test or an unmet threshold (or a signal, status null) ends here.
if (run.status !== 0) process.exit(run.status ?? 1);

const problems = [];

// Did the tests run?  In TAP, "# Subtest: name" opens a test or suite, four
// spaces of indentation per level of nesting; "ok N - name" closes it and is
// followed by a YAML block whose "type" tells a suite from a test.  A test's
// own console output only ever appears as a "# " comment line.
const passing = [];
const summary = new Map();
const path = [];
const tap = readFileSync(tapReport, "utf8").split(/\r?\n/);
for (let i = 0; i < tap.length; i++) {
  const count = /^# (tests|pass|fail|cancelled|skipped|todo) (\d+)$/.exec(tap[i]);
  // Later lines overwrite earlier ones: the runner's own totals come last.
  if (count) summary.set(count[1], Number(count[2]));
  const opened = /^( *)# Subtest: (.*)$/.exec(tap[i]);
  if (opened) path.splice(opened[1].length / 4, Infinity, opened[2]);
  const closed = /^( *)(not )?ok \d+ - (.*)$/.exec(tap[i]);
  if (!closed) continue;
  const [, indent, not, title] = closed;
  let type;
  if (tap[i + 1] === `${indent}  ---`) {
    // Step over the whole YAML block, so nothing inside it is read as TAP.
    for (i += 2; i < tap.length && tap[i] !== `${indent}  ...`; i++) {
      if (tap[i].startsWith(`${indent}  type: `)) type = tap[i].slice(indent.length + 8);
    }
  }
  // An unescaped "#" after the title starts a SKIP or TODO directive.
  if (!not && type !== "'suite'" && !/(?<!\\)# (SKIP|TODO)/i.test(title)) {
    passing.push([...path.slice(0, indent.length / 4), title].join(" \u203a "));
  }
}

for (const key of ["tests", "pass", "fail", "cancelled", "skipped", "todo"]) {
  if (!summary.has(key)) problems.push(`tests: the TAP report has no "# ${key}" line`);
}
for (const key of ["fail", "cancelled", "skipped", "todo"]) {
  if (summary.get(key) > 0) problems.push(`tests: ${summary.get(key)} reported as ${key}`);
}
if (summary.get("tests") !== summary.get("pass")) {
  problems.push(`tests: ${summary.get("tests")} tests but ${summary.get("pass")} passed`);
}

const expected = readFileSync(resolve(root, "tests/expected-tests.txt"), "utf8")
  .split(/\r?\n/)
  .filter((line) => line !== "");
const passed = new Set(passing);
const wanted = new Set(expected);
if (wanted.size === 0) problems.push("tests: tests/expected-tests.txt is empty");
// Two tests with one name would let either of them disappear unnoticed.
if (passed.size !== passing.length || wanted.size !== expected.length) {
  problems.push("tests: two tests share the same full name");
}
for (const name of expected.filter((name) => !passed.has(name))) {
  problems.push(`tests: missing (expected, did not pass): ${name}`);
}
for (const name of passing.filter((name) => !wanted.has(name))) {
  problems.push(`tests: extra (passed, not expected): ${name}`);
}
console.log(`coverage gate: ${passing.filter((name) => wanted.has(name)).length}/${expected.length} expected tests passed`);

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
    const file = relative(root, resolve(root, value)).replaceAll("\\", "/");
    // With two records for one file, the later would silently replace the first.
    if (measured.has(file)) problems.push(`${file}: more than one record in the coverage report`);
    measured.set(file, current);
  } else if (current && ["LF", "LH", "BRF", "BRH"].includes(key)) {
    current[key] = Number(value);
  }
}

const required = sources.filter((name) => name !== "src/index.ts");
if (required.length === 0) problems.push("no source files found under src/");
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
