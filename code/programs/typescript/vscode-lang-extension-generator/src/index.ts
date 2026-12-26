/**
 * The entry point of vscode-lang-extension-generator, and the only file here
 * that touches the host.  It builds the Node versions of the ports declared in
 * `generator.ts`, hands them over, and sets the exit status.  The authority it
 * gives is what `required_capabilities.json` declares: read the CLI spec and
 * the `--language-spec` file, create files under `--output-dir`, and write to
 * stdout and stderr.
 *
 * These adapters are a hand-written bridge, to be generated from the
 * capability contracts once the TypeScript capability lane exists.
 *
 * @module vscode-lang-extension-generator
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { main, type CliHost } from "./generator.js";

export * from "./generator.js";

/**
 * The CLI spec is `code/programs/vscode-lang-extension-generator.json`.  This
 * file is three directories below `code/programs` both as `src/index.ts`
 * (tsx) and as `dist/index.js` (tsc).
 */
const CLI_SPEC = path.join(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "vscode-lang-extension-generator.json",
);

const nodeHost: CliHost = {
  files: {
    listEntries: (dir) => (fs.existsSync(dir) ? fs.readdirSync(dir) : null),
    createDirectory: (dir) => void fs.mkdirSync(dir, { recursive: true }),
    // `wx`: fail if the path exists, even as a dangling symlink.
    writeNewFile: (file, content) =>
      fs.writeFileSync(file, content, { encoding: "utf-8", flag: "wx" }),
  },
  source: { readText: (file) => fs.readFileSync(file, "utf-8") },
  report: {
    out: (text) => void process.stdout.write(text),
    err: (text) => void process.stderr.write(text),
  },
  readCliSpec: () => fs.readFileSync(CLI_SPEC, "utf-8"),
};

// Run only when this file is the program, not when it is imported.
const entry = (process.argv[1] ?? "").replace(/\\/g, "/");
if (
  entry.endsWith("vscode-lang-extension-generator/src/index.ts") ||
  entry.endsWith("vscode-lang-extension-generator/dist/index.js")
) {
  main(process.argv.slice(2), nodeHost).then((code) => {
    process.exitCode = code;
  });
}
