/**
 * The per-file coverage gate, as a pure function (#22596, KILN22 P11).
 *
 * A total can hide a bad file: ten files at 100% carry one at 60% over the bar.
 * So every source file must reach the floor on its own, for lines AND for
 * branches.  Missing evidence is a failure, never a pass:
 *
 *   | what the report says                  | verdict |
 *   |---------------------------------------|---------|
 *   | nothing at all                        | FAIL    |
 *   | a source with code is absent          | FAIL    |
 *   | a file under 95% lines or branches    | FAIL    |
 *   | a source that compiles to no code     | pass (there is nothing to run) |
 *
 * A count that is blank or not a whole number, zero measured lines for a file
 * that has code, and a file reported twice are all missing evidence too.  So is
 * a report that contradicts itself:
 *
 *   | in the report                                  | why it cannot be true |
 *   |------------------------------------------------|-----------------------|
 *   | `LH` > `LF`, `BRH` > `BRF`, `FNH` > `FNF`      | more hit than found   |
 *   | `LF` (or any count) twice in one record        | which one is meant?   |
 *   | a count after `end_of_record`, before an `SF`  | it belongs to no file |
 *   | `dist/a.js` and `./dist/a.js`                  | one file, reported twice |
 *
 * A comment that tells the coverage tool to look away is refused too.
 *
 * This module reads no file.  `coverage_gate.mjs` hands it the texts.
 */

export const FLOOR = 0.95;

/** The summary counts, as `[label, found key, hit key]`. */
const COUNTS = [
  ["line", "LF", "LH", "lines"],
  ["branch", "BRF", "BRH", "branches"],
  ["function", "FNF", "FNH", "functions"],
];
const SUMMARY_KEYS = new Set(COUNTS.flatMap(([, found, hit]) => [found, hit]));

/** One spelling per file: `/` separators, no `.` or empty steps, `..` resolved. */
export function normalisePath(path) {
  const steps = [];
  const parts = path.replaceAll("\\", "/").split("/");
  for (const [at, step] of parts.entries()) {
    if (step === "." || (step === "" && at > 0)) continue;
    if (step === ".." && steps.length > 0 && steps[steps.length - 1] !== ".." && steps[steps.length - 1] !== "") {
      steps.pop();
    } else {
      steps.push(step);
    }
  }
  return steps.join("/");
}

/**
 * The records of an lcov report, keyed by normalised path.  A count that is not
 * written as digits becomes NaN (`Number("")` would be 0).  A record ends at
 * `end_of_record`; whatever is wrong with the report itself is listed in
 * `problems`.
 */
export function parseLcov(text) {
  const files = new Map();
  const problems = [];
  let current;
  let path;
  for (const line of text.split("\n")) {
    const [key, ...rest] = line.trim().split(":");
    const value = rest.join(":");
    if (key === "SF") {
      path = normalisePath(value);
      if (files.has(path)) problems.push(`${path}: reported twice`);
      current = {};
      files.set(path, current);
    } else if (key === "end_of_record") {
      if (current === undefined) problems.push("end_of_record outside a record");
      current = undefined;
    } else if (current === undefined) {
      // Only a test name, or nothing, may stand between records.
      if (key !== "TN" && key !== "") problems.push(`${key} outside a record`);
    } else if (SUMMARY_KEYS.has(key)) {
      if (Object.hasOwn(current, key)) problems.push(`${path}: ${key} given twice`);
      current[key] = /^[0-9]+$/.test(value) ? Number(value) : NaN;
    }
  }
  for (const [name, record] of files) {
    for (const [, found, hit, things] of COUNTS) {
      if (record[hit] > record[found]) problems.push(`${name}: more ${things} hit than found`);
    }
  }
  return { files, problems };
}

/** Whether compiled JavaScript holds anything that could run. */
export function hasCode(javascript) {
  return javascript.replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, "").replace(/export\s*\{\s*\}\s*;/g, "").trim() !== "";
}

/**
 * @param report  the lcov text
 * @param sources [{ name: "src/x.ts", text, built: "dist/x.js", javascript }]
 * @returns every problem found; an empty list means the gate passes
 */
export function judge(report, sources) {
  const { files: measured, problems } = parseLcov(report);
  if (measured.size === 0) problems.push("the coverage report is empty");
  if (sources.length === 0) problems.push("no sources to judge");
  for (const { name, text, built, javascript } of sources) {
    if (/node:coverage|c8 ignore|istanbul ignore/.test(text)) problems.push(`${name}: a coverage-ignore comment`);
    const record = measured.get(normalisePath(built));
    if (record === undefined) {
      if (hasCode(javascript)) problems.push(`${name}: not in the coverage report`);
      continue;
    }
    for (const [label, found, hit] of [["line", record.LF, record.LH], ["branch", record.BRF, record.BRH]]) {
      // A count that is absent or is not a number proves nothing.
      if (!(Number.isInteger(found) && Number.isInteger(hit))) {
        problems.push(`${name}: no ${label} counts`);
      } else if (label === "line" && found === 0 && hasCode(javascript)) {
        problems.push(`${name}: no lines were measured`);
      } else if (found > 0 && hit / found < FLOOR) {
        problems.push(`${name}: ${label} coverage ${((100 * hit) / found).toFixed(2)}% is under ${100 * FLOOR}%`);
      }
    }
  }
  return problems;
}
