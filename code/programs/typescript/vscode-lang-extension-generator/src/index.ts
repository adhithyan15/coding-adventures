/**
 * The entry point of vscode-lang-extension-generator: it takes the Node
 * adapters from `node-host.ts`, hands them to `main`, and sets the exit status.
 *
 * @module vscode-lang-extension-generator
 */

import { main } from "./generator.js";
import { nodeHost } from "./node-host.js";

export * from "./generator.js";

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
