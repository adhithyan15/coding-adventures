/**
 * repo-state.ts — a digest of the repository state the render stage reads.
 *
 * The render stage reads files that are not pipeline inputs: the docs sources
 * (`code/specs/*.md`, package READMEs), the manifests and CLI spec files the
 * "Used across the repository" page counts, the prose pages, the wayback
 * collection, the stylesheet and the lesson shards.  Forme caches by the
 * revisions of a stage's declared inputs and configuration, and only a source
 * stage can declare external state, so an incremental build (no `forme clean`)
 * would otherwise reuse the emitted pages after one of those files changed.
 * Measured while writing PF-021: edit a spec, run `forme build`, and the old
 * page is published again.  (Recorded as a lesson: lessons.d/.)
 *
 * The workaround lives in `forme.config.ts`: the render stage's configuration
 * carries this digest, which changes whenever the repository state does:
 *
 *   sha256( HEAD commit
 *           + `git diff HEAD`            every uncommitted change to tracked files
 *           + untracked, non-ignored paths )
 *
 * It is conservative on purpose (any commit invalidates the cache, which costs
 * one 12-second build) and never stale for tracked files.  Outside a git
 * checkout there is no way to know, so the digest is the fixed string
 * "no-git" and `forme clean` is the way to rebuild.
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import { gitExecutable } from "./claims.ts";

export function repoStateDigest(repoRoot: string): string {
  const cwd = resolve(repoRoot);
  const git = (...args: string[]): Buffer => execFileSync(gitExecutable(), args, { cwd, maxBuffer: 1 << 29, stdio: ["ignore", "pipe", "ignore"] });
  try {
    const hash = createHash("sha256");
    hash.update(git("rev-parse", "HEAD"));
    hash.update(git("diff", "HEAD", "--no-ext-diff", "--binary"));
    hash.update(git("ls-files", "-o", "--exclude-standard", "-z"));
    return hash.digest("hex");
  } catch {
    return "no-git";
  }
}
