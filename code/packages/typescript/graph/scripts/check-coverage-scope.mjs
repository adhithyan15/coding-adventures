import { readdirSync, readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, relative, resolve, sep } from "node:path";

const packageRoot = process.cwd();
const sourceRoot = resolve(packageRoot, "src");
const emittedRoot = resolve(packageRoot, "dist-test/src");
const sourceFiles = listFiles(sourceRoot, ".ts");
const emittedFiles = listFiles(emittedRoot, ".js");

function fail(message) {
  throw new Error(`graph coverage scope: ${message}`);
}

function listFiles(directory, suffix) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = resolve(directory, entry.name);
    if (entry.isDirectory()) return listFiles(path, suffix);
    return entry.isFile() && entry.name.endsWith(suffix) ? [path] : [];
  });
}

function relativeInventory(files, root, suffix) {
  const values = files.map((file) => relative(root, file));
  if (values.some((value) => value.includes(sep))) {
    fail(`nested src paths need explicit coverage-report path parsing: ${values.join(", ")}`);
  }
  return values.map((value) => value.slice(0, -suffix.length)).sort();
}

function assertSourceMapPairs() {
  const sources = relativeInventory(sourceFiles, sourceRoot, ".ts");
  const emitted = relativeInventory(emittedFiles, emittedRoot, ".js");
  if (JSON.stringify(sources) !== JSON.stringify(emitted)) {
    fail(`TypeScript/emitted JavaScript inventory differs: ${sources.join(", ")} vs ${emitted.join(", ")}`);
  }

  for (const emittedFile of emittedFiles) {
    const mapPath = `${emittedFile}.map`;
    const map = JSON.parse(readFileSync(mapPath, "utf8"));
    const relativeSource = relative(emittedRoot, emittedFile).replace(/\.js$/, ".ts");
    const expectedSource = resolve(sourceRoot, relativeSource);
    const mappedSources = map.sources.map((source) => resolve(dirname(mapPath), map.sourceRoot, source));
    if (map.file !== relative(emittedRoot, emittedFile) && map.file !== emittedFile.split(sep).at(-1)) {
      fail(`${relative(emittedRoot, emittedFile)} source map names unexpected emitted file ${map.file}`);
    }
    if (mappedSources.length !== 1 || mappedSources[0] !== expectedSource) {
      fail(`${relative(emittedRoot, emittedFile)} source map does not point only to ${relative(packageRoot, expectedSource)}`);
    }
  }
  return emitted.map((file) => `${file}.js`);
}

function coverageRows(report) {
  const start = report.indexOf("# start of coverage report");
  const end = report.indexOf("# end of coverage report", start);
  if (start < 0 || end < 0) fail("Node did not emit a complete built-in coverage report");
  const body = report.slice(start, end);
  const rows = [];
  for (const line of body.split("\n")) {
    const match = line.match(/^\s*#\s+(\S+\.js)\s*\|\s*([\d.]+)\s*\|\s*([\d.]+)/);
    if (match) rows.push({ file: match[1], lines: Number(match[2]), branches: Number(match[3]) });
  }
  const summary = body.match(/^#\s+all files\s*\|\s*([\d.]+)\s*\|\s*([\d.]+)/m);
  if (!summary) fail("Node did not emit the aggregate all-files coverage row");
  return { rows, lines: Number(summary[1]), branches: Number(summary[2]), body };
}

try {
  const expectedFiles = assertSourceMapPairs();
  const include = process.env.GRAPH_COVERAGE_INCLUDE ?? "dist-test/src/**";
  const minLines = process.env.GRAPH_COVERAGE_LINES ?? "95";
  const minBranches = process.env.GRAPH_COVERAGE_BRANCHES ?? "95";
  const tests = readdirSync(resolve(packageRoot, "dist-test/tests"))
    .filter((file) => file.endsWith(".test.js"))
    .sort()
    .map((file) => `dist-test/tests/${file}`);
  if (tests.length === 0) fail("no emitted test files were found");

  const result = spawnSync(process.execPath, [
    "--experimental-test-coverage",
    `--test-coverage-include=${include}`,
    "--test-coverage-exclude=dist-test/tests/**",
    `--test-coverage-lines=${minLines}`,
    `--test-coverage-branches=${minBranches}`,
    "--test",
    ...tests,
  ], { cwd: packageRoot, encoding: "utf8" });
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
  const report = coverageRows(result.stdout ?? "");
  const actualFiles = report.rows.map((row) => row.file).sort();
  if (JSON.stringify(actualFiles) !== JSON.stringify(expectedFiles)) {
    process.stdout.write(output);
    fail(`coverage report inventory mismatch; expected graph-owned emitted files [${expectedFiles.join(", ")}] but saw [${actualFiles.join(", ")}]`);
  }
  if (report.body.includes("disjoint-set") || report.body.includes("node_modules")) {
    process.stdout.write(output);
    fail("coverage report contains a linked dependency path");
  }
  if (!/^# fail 0$/m.test(result.stdout ?? "")) {
    process.stdout.write(output);
    fail("the full emitted graph test suite did not report zero failures");
  }
  if (result.status !== 0) {
    process.stdout.write(output);
    process.exit(result.status ?? 1);
  }
  if (report.lines < Number(minLines) || report.branches < Number(minBranches)) {
    process.stdout.write(output);
    fail(`coverage ${report.lines}% lines / ${report.branches}% branches is below ${minLines}% / ${minBranches}%`);
  }
  process.stdout.write(output);
  process.stdout.write(`# graph coverage scope verified: ${expectedFiles.join(", ")} (source-mapped to src; no linked dependency rows)\n`);
} catch (error) {
  process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
  process.exitCode = 1;
}
