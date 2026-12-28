/**
 * path-lookup.ts -- which program a bare name means (#23067, CWE-427).
 *
 * @module path-lookup
 */

import { accessSync, constants, statSync } from "node:fs";

/**
 * The first program called `name` on `PATH`, as an absolute path (CWE-427).
 *
 * Windows looks in the current directory before `PATH` when asked for a bare
 * name, so a `df.exe` left beside someone's files would run. An empty or
 * relative entry of `PATH` means the current directory too, and is skipped.
 *
 * @param isProgram  Is this file there to be run?
 */
export function findOnPath(
  name: string,
  env: Record<string, string | undefined>,
  platform: string,
  isProgram: (file: string) => boolean = executable,
): string | undefined {
  const windows = platform === "win32";
  // Windows matches variable names whatever their case; it is often `Path`.
  const key = windows ? Object.keys(env).find((k) => k.toUpperCase() === "PATH") : "PATH";
  const directories = (key === undefined ? "" : (env[key] ?? "")).split(windows ? ";" : ":");
  // With a drive or a share: `\bin` alone depends on the current drive.
  const absolute = windows ? /^([A-Za-z]:[\\/]|\\\\)/ : /^\//;
  // Without a shell, Windows starts only these two kinds.
  const endings = windows ? [".exe", ".com"] : [""];
  for (const directory of directories) {
    if (!absolute.test(directory)) continue;
    for (const ending of endings) {
      const separator = /[\\/]$/.test(directory) ? "" : windows ? "\\" : "/";
      const file = `${directory}${separator}${name}${ending}`;
      if (isProgram(file)) return file;
    }
  }
  return undefined;
}

function executable(file: string): boolean {
  try {
    if (!statSync(file).isFile()) return false;
    accessSync(file, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}
