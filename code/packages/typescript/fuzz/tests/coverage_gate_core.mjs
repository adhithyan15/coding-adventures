/**
 * The per-file coverage gate, as a pure function (#22596, KILN22 P11).
 *
 * A total can hide a bad file: ten files at 100% carry one at 60% over the bar.
 * So every source file must reach the floor on its own, for lines AND for
 * branches.  Missing evidence is a failure, never a pass:
 *
 *   | what the report or the sources say            | verdict |
 *   |-----------------------------------------------|---------|
 *   | nothing at all                                | FAIL    |
 *   | a source file is absent from the report       | FAIL    |
 *   | a count is absent, blank, zero or not digits  | FAIL    |
 *   | a count or a file appears twice               | FAIL    |
 *   | more hit than found (LH>LF, BRH>BRF)          | FAIL    |
 *   | a file under 95% of lines or of branches      | FAIL    |
 *   | a source holds a coverage-ignore comment      | FAIL    |
 *
 * This module reads no file.  `coverage_gate.mjs` hands it the texts.
 */

export const FLOOR = 95;

/**
 * lcov is a list of records: "SF:<file>", "KEY:<number>" lines, then
 * "end_of_record".  LF/LH are lines found/hit, BRF/BRH branches found/hit.
 * Returns the records keyed by "/"-separated path, plus everything that was
 * written twice.
 */
export function parseLcov(text) {
  const files = new Map();
  const repeated = [];
  let path;
  let record;
  for (const line of text.split("\n")) {
    const [key, ...rest] = line.trim().split(":");
    const value = rest.join(":");
    if (key === "SF") {
      path = value.replaceAll("\\", "/");
      if (files.has(path)) repeated.push(`${path}: reported twice`);
      record = {};
      files.set(path, record);
    } else if (key === "end_of_record") {
      record = undefined;
    } else if (record !== undefined && ["LF", "LH", "BRF", "BRH"].includes(key)) {
      if (key in record) repeated.push(`${path}: ${key} written twice`);
      // Number("") is 0, so only a string of digits counts.
      record[key] = /^[0-9]+$/.test(value) ? Number(value) : NaN;
    }
  }
  return { files, repeated };
}

/**
 * @param report  the lcov text
 * @param sources [{ name: "src/x.ts", built: "dist/x.js", text }], one entry
 *                for every file in src/
 * @returns every problem found; an empty list means the gate passes
 */
export function judge(report, sources) {
  const { files: measured, repeated: problems } = parseLcov(report);
  if (measured.size === 0) problems.push("the coverage report is empty");
  if (sources.length === 0) problems.push("no sources to judge");
  for (const { name, built, text } of sources) {
    if (!name.endsWith(".ts")) {
      problems.push(`${name}: not a .ts file, so nothing would measure it`);
      continue;
    }
    if (/node:coverage|c8 ignore|istanbul ignore/.test(text)) {
      problems.push(`${name}: a coverage-ignore comment`);
    }
    const record = measured.get(built);
    if (record === undefined) {
      problems.push(`${name}: not in the coverage report`);
      continue;
    }
    for (const [label, found, hit] of [
      ["line", record.LF, record.LH],
      ["branch", record.BRF, record.BRH],
    ]) {
      if (!Number.isInteger(found) || !Number.isInteger(hit) || found === 0) {
        problems.push(`${name}: no ${label} counts`);
      } else if (hit > found) {
        problems.push(`${name}: impossible ${label} counts, ${hit} hit of ${found}`);
      } else if (hit * 100 < found * FLOOR) {
        problems.push(`${name}: ${label} coverage ${((100 * hit) / found).toFixed(2)}% is under ${FLOOR}%`);
      }
    }
  }
  return problems;
}
