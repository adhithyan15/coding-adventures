/**
 * Run the TF01 self-corpus through the library, for BUILD.
 *
 * The harness proves it can tell pass from fail: every case in
 * `test-bootstrap-v1/cases.tfv` must agree with it, and under
 * `--sabotage always-pass` (TF01 section 6) some must not.  BUILD runs both,
 * here, so that a change to the harness is judged by its own build.  The user's
 * command line is `typescript/test-bootstrap-cli`, which depends on this
 * package and so cannot be called from it.
 *
 * A test entry: it reads that one committed file and writes to the two streams.
 */
import { readFileSync } from "node:fs";
import process from "node:process";
import { buildSelfCorpusSuite } from "../dist/corpus.js";
import { parseArgs } from "../dist/harness.js";
import { reportLine, tapText } from "../dist/tap-out.js";
import { parseFile } from "../dist/tfv.js";

const corpus = new URL("../../../../specs/fixtures/test-bootstrap-v1/cases.tfv", import.meta.url);
const records = parseFile(readFileSync(corpus, "utf-8"));
const { seed, sabotage } = parseArgs(process.argv.slice(2));

const summary = await buildSelfCorpusSuite(records).run({
  seed,
  sabotage,
  tap: tapText((line) => process.stdout.write(`${line}\n`)),
  report: {
    info: (line) => process.stdout.write(`${reportLine("info", line)}\n`),
    problem: (line) => process.stderr.write(`${reportLine("problem", line)}\n`),
  },
});
// No cases would be a vacuous pass.
process.exitCode = records.length > 0 ? summary.exitCode : 1;
