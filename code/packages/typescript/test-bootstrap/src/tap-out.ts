/**
 * The text of each TAP record, as `host-tap-out` fixes it.  Pure: the caller
 * supplies where a line goes.
 *
 * Everything that varies is escaped so that it stays on its own line.  For
 * example an id holding a line feed followed by `ok 1 - forged` is written as
 * `...\\u000aok 1 - forged` on the `Bail out!` line, not as a second line.
 */
import type { BailReason, HostTapOut } from "./host-ports.js";

// What `host-report` escapes: backslash, C0, DEL and C1, the line separators,
// the bidi controls and lone surrogates.
const UNSAFE = /[\\\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]|\p{Surrogate}/gu;
// The same set without what JSON.stringify has already escaped (backslash, C0,
// surrogates).
const UNSAFE_IN_JSON = /[\u007f-\u009f\u061c\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g;

const unicodeEscape = (c: string): string => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`;

/** An id or lane, written inline.  Legal test ids come out unchanged. */
function inline(text: string): string {
  return text
    .replace(UNSAFE, (c) => (c === "\\" ? "\\\\" : unicodeEscape(c)))
    .replace(/##\[/g, "#\\u0023["); // a CI runner's legacy command syntax
}

// `#\\u0023[` is still valid JSON and reads back as `##[`.
const json = (text: string): string =>
  JSON.stringify(text)
    .replace(UNSAFE_IN_JSON, unicodeEscape)
    .replace(/##\[/g, "#\\u0023[");

/**
 * One diagnostic as one line, for a `HostReport` implementation: a panic's stack
 * has line breaks, and may hold text that looks like TAP or a CI command.
 */
export function reportLine(prefix: "info" | "problem", text: string): string {
  return `${prefix}: ${inline(text)}`;
}

const BAIL_TEXT: Record<BailReason, string> = {
  InvalidTestId: "invalid test id",
  DuplicateTestId: "duplicate test id",
  InvalidFailureId: "invalid failure id",
};

/** A `HostTapOut` that builds the lines and hands each to `writeLine`. */
export function tapText(writeLine: (line: string) => void): HostTapOut {
  return Object.freeze({
    header(lane: string, seed: bigint): void {
      writeLine("TAP version 14");
      writeLine(`# tf-lane: ${inline(lane)}`);
      writeLine(`# tf-seed: ${seed}`);
    },
    plan(total: number): void {
      writeLine(`1..${total}`);
    },
    ok(number: number, id: string): void {
      writeLine(`ok ${number} - ${inline(id)}`);
    },
    notOk(number: number, id: string, failureId: string, message: string): void {
      writeLine(`not ok ${number} - ${inline(id)}`);
      writeLine("  ---");
      writeLine(`  failure_id: ${json(failureId)}`);
      writeLine(`  message: ${json(message)}`);
      writeLine("  ...");
    },
    bail(reason: BailReason, id: string | null): void {
      const which = id === null ? "" : ` ${inline(id)}`;
      writeLine(`Bail out! ${BAIL_TEXT[reason]}${which}`);
    },
  });
}
