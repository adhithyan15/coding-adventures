// backlog.ts — concurrency-safe ids for the curriculum backlog.
//
// The human-languages backlog (`code/learning/human-languages/BACKLOG.d/`) is
// the one registered document whose entries carry an id in their heading.
// Two branches allocating "the next number" at the same moment would both
// pick it, so after the cutover rank the id also carries a fingerprint of the
// subject, and `--check` verifies it. This is curriculum policy rather than
// sharding, and it moves to the human-languages repository at cutover with
// the backlog itself (REPO01 Phase 4). It lives in this package until then
// because `doc-shard-cli --check` is what enforces it.

import { createHash } from "node:crypto";
import { DOC_META_SHARD } from "./doc-shard.js";
import { stripControlCharacters } from "./report.js";

/** The backlog's document path, relative to the repository root. */
export const BACKLOG_PATH = "code/learning/human-languages/BACKLOG.md";
const BACKLOG_FINGERPRINT_CUTOVER_RANK = 5_000;
const BACKLOG_HEADING = /^## HL-C([0-9]+)(?:-([0-9a-f]{8}))? — (\S(?:.*\S)?)$/u;

/**
 * Allocate the stable id for a new backlog subject.
 *
 * The decimal portion preserves the familiar chronological sequence. The
 * subject fingerprint is the concurrency-safe identity: two branches may both
 * select the same next number, but different subjects cannot silently claim the
 * same id. NFC makes the result independent of canonically equivalent Unicode
 * input, while retaining case and punctuation keeps genuinely different titles
 * distinct.
 */
export function backlogIdForSubject(sequence: number, subject: string): string {
  const normalized = subject.normalize("NFC").trim();
  if (!Number.isSafeInteger(sequence) || sequence < 1) {
    throw new Error(`backlog id sequence must be a positive safe integer, got ${sequence}`);
  }
  if (normalized.length === 0) {
    throw new Error("backlog id subject must not be empty");
  }
  const fingerprint = createHash("sha256")
    .update(normalized, "utf8")
    .digest("hex")
    .slice(0, 8);
  return `HL-C${sequence}-${fingerprint}`;
}

/** Validate post-cutover backlog headings without rewriting historical shards. */
export function backlogIdentityErrors(shards: ReadonlyMap<string, string>): string[] {
  const errors: string[] = [];
  const seen = new Map<string, string>();
  for (const [name, body] of shards) {
    if (name === DOC_META_SHARD) continue;
    const rank = Number.parseInt(name.slice(0, 5), 10);
    if (rank <= BACKLOG_FINGERPRINT_CUTOVER_RANK) continue;
    const heading = body.split("\n", 1)[0];
    const match = BACKLOG_HEADING.exec(heading);
    if (match === null || match[2] === undefined) {
      errors.push(
        `${name}: new backlog headings must use ` +
          "'## HL-C<number>-<subject fingerprint> — <subject>'",
      );
      continue;
    }
    const [, sequence, fingerprint, subject] = match;
    const expected = backlogIdForSubject(Number(sequence), subject);
    const actual = `HL-C${sequence}-${fingerprint}`;
    if (actual !== expected) {
      // The subject is contributor-written text. Strip control characters so
      // an escape sequence or a bidi override in a heading cannot rewrite the
      // very line that reports it on a maintainer's terminal.
      errors.push(
        `${name}: backlog id '${actual}' must be '${expected}' for subject ` +
          `'${stripControlCharacters(subject)}'`,
      );
      continue;
    }
    const previous = seen.get(actual);
    if (previous !== undefined) {
      errors.push(`${name}: backlog id '${actual}' is already owned by ${previous}`);
    } else {
      seen.set(actual, name);
    }
  }
  return errors;
}

/**
 * The next free id for `subject`, given the backlog's current shard bodies.
 *
 * Pure: the caller reads the shards (through its scoped port) and passes the
 * bodies in. The largest `HL-C<n>` heading wins, so the next id is `n + 1`.
 */
export function nextBacklogIdFrom(bodies: Iterable<string>, subject: string): string {
  let maximum = 0;
  for (const body of bodies) {
    const match = /^## HL-C([0-9]+)/u.exec(body);
    if (match !== null) maximum = Math.max(maximum, Number(match[1]));
  }
  return backlogIdForSubject(maximum + 1, subject);
}
