/**
 * Read a tracked repository file, refusing symbolic links.
 *
 * Why: the docs and lessons generators publish the *contents* of files that
 * git lists.  Git happily tracks a symlink, and `readFileSync` follows it, so a
 * link committed as `README.md -> /etc/passwd` (or into a private checkout)
 * would be copied onto the public site.  `lstat` looks at the link itself, so
 * we can reject it before reading.  Failing loudly is deliberate: a symlink in
 * a docs path is never legitimate, and silently skipping it would hide it.
 */
import { lstatSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

export function readRegularFile(root: string, path: string): string {
  const full = resolve(root, path);
  if (lstatSync(full).isSymbolicLink()) throw new Error(`refusing to read ${path}: it is a symbolic link`);
  return readFileSync(full, "utf8");
}
