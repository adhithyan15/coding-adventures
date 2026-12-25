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
 * that has code, and a file reported twice are all missing evidence too.
 *
 * A comment that tells the coverage tool to look away is refused too.
 *
 * This module reads no file.  `coverage_gate.mjs` hands it the texts.
 */

export const FLOOR = 0.95;

/**
 * `SF:`/`LF:`/`LH:`/`BRF:`/`BRH:` records, keyed by `/`-separated path.  A
 * count that is not written as digits becomes NaN (`Number("")` would be 0),
 * and a path reported a second time is listed in `repeated`.
 */
export function parseLcov(text) {
  const files = new Map();
  const repeated = [];
  let current;
  for (const line of text.split("\n")) {
    const [key, ...rest] = line.trim().split(":");
    const value = rest.join(":");
    if (key === "SF") {
      const path = value.replaceAll("\\", "/");
      if (files.has(path)) repeated.push(path);
      current = {};
      files.set(path, current);
    } else if (current !== undefined && ["LF", "LH", "BRF", "BRH"].includes(key)) {
      current[key] = /^[0-9]+$/.test(value) ? Number(value) : NaN;
    }
  }
  return { files, repeated };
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
  const { files: measured, repeated } = parseLcov(report);
  const problems = repeated.map((path) => `${path}: reported twice`);
  if (measured.size === 0) problems.push("the coverage report is empty");
  if (sources.length === 0) problems.push("no sources to judge");
  for (const { name, text, built, javascript } of sources) {
    if (/node:coverage|c8 ignore|istanbul ignore/.test(text)) problems.push(`${name}: a coverage-ignore comment`);
    const record = measured.get(built);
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
