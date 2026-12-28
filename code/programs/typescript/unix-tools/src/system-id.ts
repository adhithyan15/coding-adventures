/**
 * system-id -- the system's `id` program, by its absolute path.
 *
 * Node cannot turn a group ID into a name, so `id` and `groups` ask the
 * system. They must not ask for "id": a bare name is looked up on `PATH`, and
 * an entry of `PATH` that is not UTF-8 reaches Node naming some other
 * directory, whose `id` would then be run (#24028). So there is no shell and
 * no lookup, only these two places.
 *
 * @module system-id
 */

import { execFileSync } from "node:child_process";
import { accessSync, constants } from "node:fs";

/** Where the system keeps `id`. */
const CANDIDATES = ["/usr/bin/id", "/bin/id"];

/** Run `id` with `args` and return what it printed. */
export type SystemId = (args: string[]) => string;

function executable(file: string): boolean {
  try {
    accessSync(file, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

/**
 * The `SystemId` of this machine. The two questions it asks of the host are
 * parameters, so that a test can answer them.
 *
 * @throws  If there is no `id` program, or it fails.
 */
export function systemId(
  args: string[],
  exists: (file: string) => boolean = executable,
  run: (file: string, args: string[]) => string = (file, argv) =>
    execFileSync(file, argv, { encoding: "utf-8" }),
): string {
  const command = CANDIDATES.find(exists);
  if (command === undefined) throw new Error("no id command");
  return run(command, args);
}
