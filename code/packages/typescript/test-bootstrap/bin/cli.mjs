#!/usr/bin/env node
import * as fs from "node:fs";
import * as path from "node:path";
import process from "node:process";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  testBootstrapCliSpec,
  parseFile,
  buildSelfCorpusSuite,
  USAGE_EXIT,
  Parser,
  ParseErrors,
  tapText,
  reportLine,
} from "../dist/index.js";

function readStagedSuite(file) {
  try {
    const stored = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fs.readFileSync(file));
    const corpus = JSON.parse(stored);
    if (typeof corpus === "string" && !/[\uD800-\uDFFF]/u.test(corpus)) {
      return buildSelfCorpusSuite(parseFile(corpus));
    }
  } catch {
    return undefined;
  }
  return undefined;
}

async function main() {
  let parseResult;
  try {
    const parser = new Parser(testBootstrapCliSpec, process.argv);
    parseResult = parser.parse();
  } catch (err) {
    if (err instanceof ParseErrors) {
      for (const e of err.errors) {
        console.error(`usage error [${e.code}]: ${e.message}`);
      }
    } else {
      console.error(`usage error: ${err instanceof Error ? err.message : String(err)}`);
    }
    process.exit(USAGE_EXIT);
  }

  // Handle help
  if ("text" in parseResult) {
    process.stdout.write(parseResult.text + "\n");
    process.exit(0);
  }

  // Handle version
  if ("version" in parseResult && !("flags" in parseResult)) {
    const { version } = JSON.parse(fs.readFileSync(new URL("../package.json", import.meta.url), "utf-8"));
    if (typeof version !== "string" || version.length === 0) throw new Error("package version is missing");
    process.stdout.write(version + "\n");
    process.exit(0);
  }

  const { flags, arguments: args } = parseResult;
  const rawFiles = args.files;
  const files = (
    Array.isArray(rawFiles)
      ? rawFiles.flat().map(String)
      : typeof rawFiles === "string"
      ? [rawFiles]
      : []
  ).filter((f) => f.length > 0);

  const forceSelfCorpus = Boolean(flags["self-corpus"]);
  const seed = typeof flags.seed === "number" ? flags.seed : 0;
  const sabotage = typeof flags.sabotage === "string" ? flags.sabotage : "none";
  const reporter = typeof flags.reporter === "string" ? flags.reporter : "tap";
  const filter = typeof flags.filter === "string" ? flags.filter : undefined;
  const bail = Boolean(flags.bail);
  const timeout = typeof flags.timeout === "number" ? flags.timeout : 5000;

  // If specific files are given and --self-corpus is not forced, execute files
  if (files.length > 0 && !forceSelfCorpus) {
    // Test files understand only `never-pass` (src/sabotage.ts).  Accepting any
    // other mode here would run them unsabotaged and report that as a result.
    if (sabotage !== "none" && sabotage !== "never-pass") {
      console.error(`usage error: --sabotage ${sabotage} does not apply to test files; use never-pass`);
      process.exit(USAGE_EXIT);
    }
    const resolvedFiles = files.map((f) => path.resolve(process.cwd(), f));
    for (const f of resolvedFiles) {
      if (!fs.existsSync(f)) {
        console.error(`test file not found: ${f}`);
        process.exit(1);
      }
    }

    // `never-pass` reaches test files through this package's preload entry.
    const preload =
      sabotage === "never-pass" ? ["--import", new URL("../dist/never-pass.js", import.meta.url).href] : [];
    const nodeArgs = [
      "--experimental-strip-types",
      ...preload,
      "--test",
      ...resolvedFiles,
    ];

    const cleanEnv = { ...process.env };
    delete cleanEnv.NODE_TEST_CONTEXT;

    const child = spawnSync(process.execPath, nodeArgs, {
      stdio: "pipe",
      encoding: "utf-8",
      env: {
        ...cleanEnv,
        TF_SEED: String(seed),
      },
    });

    if (child.stdout) {
      process.stdout.write(child.stdout);
    }
    if (child.stderr) {
      process.stderr.write(child.stderr);
    }
    process.exit(child.status ?? (child.signal ? 1 : 0));
  }

  // Otherwise, run self-corpus.  Its one sabotage mode is `always-pass`; running
  // it under another name would claim a check that was not made.
  if (sabotage !== "none" && sabotage !== "always-pass") {
    console.error("usage error: the self-corpus accepts only --sabotage always-pass");
    process.exit(USAGE_EXIT);
  }
  const __dirname = path.dirname(fileURLToPath(import.meta.url));
  const candidates = [
    { file: process.env.TF_CORPUS, json: false },
    { file: path.resolve(__dirname, "../dist/fixtures/test-bootstrap-v1/cases.json"), json: true },
    { file: path.resolve(__dirname, "../../../../specs/fixtures/test-bootstrap-v1/cases.tfv"), json: false },
    { file: path.resolve(process.cwd(), "specs/fixtures/test-bootstrap-v1/cases.tfv"), json: false },
    { file: path.resolve(process.cwd(), "code/specs/fixtures/test-bootstrap-v1/cases.tfv"), json: false },
  ];

  const corpus = candidates.find(({ file }) => file !== undefined && fs.existsSync(file));

  if (!corpus) {
    console.error("test-bootstrap-v1/cases.tfv could not be found");
    process.exit(1);
  }

  const suite = corpus.json
    ? readStagedSuite(corpus.file)
    : buildSelfCorpusSuite(parseFile(fs.readFileSync(corpus.file, "utf-8")));
  if (suite === undefined) {
    console.error("invalid staged test-bootstrap corpus");
    process.exit(1);
  }

  const summary = await suite.run({
    seed: BigInt(seed),
    sabotage: sabotage === "always-pass",
    // The harness owns no output stream; this is where they are wired in.
    tap: tapText((line) => process.stdout.write(line + "\n")),
    report: {
      info: (line) => process.stdout.write(reportLine("info", line) + "\n"),
      problem: (line) => process.stderr.write(reportLine("problem", line) + "\n"),
    },
  });

  process.exit(summary.exitCode);
}

main().catch((err) => {
  console.error("unexpected fatal error:", err);
  process.exit(1);
});
