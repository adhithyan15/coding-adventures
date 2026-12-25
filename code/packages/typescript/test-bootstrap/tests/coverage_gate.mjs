/**
 * The gate's entry: reads the report and the sources named by tsconfig.json
 * (which check_source_list.py holds equal to src/), and reports the verdict of
 * coverage_gate_core.mjs.  Run from the package directory:
 *
 *   node tests/coverage_gate.mjs dist/coverage.lcov
 *
 * hand-written bridge; to be generated from Warrant capability contracts.
 */
import { readFileSync } from "node:fs";
import process from "node:process";
import { judge } from "./coverage_gate_core.mjs";

const read = (path) => readFileSync(path, "utf-8");
const sources = JSON.parse(read("tsconfig.json"))
  .files.filter((name) => !name.endsWith(".d.ts"))
  .map((name) => {
    const built = name.replace(/^src\//, "dist/").replace(/\.ts$/, ".js");
    return { name, text: read(name), built, javascript: read(built) };
  });

const problems = judge(read(process.argv[2]), sources);
for (const problem of problems) console.error(`coverage gate: ${problem}`);
if (problems.length === 0) console.log(`coverage gate: ${sources.length} sources at 95% or more`);
process.exitCode = problems.length === 0 ? 0 : 1;
