/**
 * node-io -- plugging a tool into the real process. The boundary: the only
 * module, besides `node-safe-fs.ts`, through which the file-changing tools
 * reach the host.
 *
 * @module node-io
 */

import { fstatSync, readFileSync } from "node:fs";
import { createNodeFs } from "./node-safe-fs.js";
import type { SplitIo } from "./split.js";
import type { Exit, OpenFs } from "./tool-io.js";

export const nodeIo: SplitIo = Object.freeze({
  stdout: (text: string) => void process.stdout.write(text),
  stderr: (text: string) => void process.stderr.write(text),
  umask: () => process.umask(),
  // Standard input is described by its descriptor, so that `split < xaa`
  // still knows that xaa is its input.
  stdin: () => ({ info: fstatSync(0, { bigint: true }), content: readFileSync(0) }),
});

/**
 * Run a tool on this process, unless a test is importing it.
 *
 * The status is left in `process.exitCode`, not passed to `process.exit`,
 * which could cut off output still on its way down a pipe.
 */
export function runAsProgram(
  run: (argv: string[], io: SplitIo, openFs: OpenFs, exit: Exit) => void,
): void {
  if (process.env.VITEST) return;
  run(
    process.argv,
    nodeIo,
    () => createNodeFs(process.platform),
    (status) => {
      process.exitCode = status;
    },
  );
}
