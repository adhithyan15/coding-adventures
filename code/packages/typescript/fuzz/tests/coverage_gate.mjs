/**
 * The gate's entry, and the only part of it that touches the host: it reads the
 * lcov report and the files in src/, and reports the verdict of
 * coverage_gate_core.mjs.  Run from the package directory, after the tests:
 *
 *   node tests/coverage_gate.mjs dist/coverage.lcov
 *
 * Hand-written bridge; to be generated from Warrant capability contracts.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import process from "node:process";
import { judge } from "./coverage_gate_core.mjs";

const sources = readdirSync("src", { recursive: true, withFileTypes: true })
  .filter((entry) => !entry.isDirectory())
  .map((entry) => {
    const name = relative(".", join(entry.parentPath, entry.name)).replaceAll("\\", "/");
    const built = name.replace(/^src\//, "dist/").replace(/\.ts$/, ".js");
    // A symlink is not followed: it has no text and cannot pass as a source.
    return entry.isFile()
      ? { name, built, text: readFileSync(name, "utf-8") }
      : { name: `${name} (not a regular file)`, built, text: "" };
  });

const problems = judge(readFileSync(process.argv[2], "utf-8"), sources);
for (const problem of problems) console.error(`coverage gate: ${problem}`);
if (problems.length === 0) console.log(`coverage gate: ${sources.length} sources at 95% or more`);
process.exitCode = problems.length === 0 ? 0 : 1;
