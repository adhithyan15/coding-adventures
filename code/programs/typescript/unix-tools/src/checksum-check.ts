/**
 * checksum-check -- the `-c` half of `md5sum` and `sha256sum`: read a list,
 * hash each file it names, and say what was found. The two tools differ only
 * in the digest, so they share this.
 *
 * === Bytes, not text ===
 *
 * A file name on Linux is a string of bytes, and need not be UTF-8. Decoding a
 * list as UTF-8 turns every stray byte into U+FFFD, so the Latin-1 name
 * `caf\xe9` would open a *different* file, `caf<U+FFFD>`, and report on that.
 *
 * So the list is read as a **byte string**: Latin-1 decoding, which makes one
 * character (U+0000 to U+00FF) of every byte and can always be undone.
 *
 *     list bytes  ->  byte string  ->  parse lines  ->  name bytes  ->  open
 *
 * The line format is all ASCII, so parsing works on it unchanged. A name goes
 * back to the very bytes the list held before it is opened, and is decoded as
 * UTF-8 only to be shown (`checksum-names.ts`).
 *
 * Windows names are UTF-16, so a name that is not UTF-8 cannot be handed over
 * faithfully there. It is refused and counted as unreadable (`bytePaths`).
 *
 * === An entry named `-` ===
 *
 * `-` is what hashing standard input writes, so `-c` reads standard input for
 * it. It never opens a file called `-` (which would let a planted `./-` say
 * `-: OK`). When the list itself came from standard input there is nothing
 * else to read, and, as in GNU, such a line is badly formatted. That holds
 * however the list was spelt: GNU knows only `-`, and with `-c /dev/stdin`
 * hashes the used-up stream, so a line holding the digest of nothing is OK.
 *
 * Whether a named list is standard input may also be impossible to tell
 * (`fstat(0)` failed). Then `-` can neither be read nor be called badly
 * formatted, which fails a run only under `--strict`. It is an entry that
 * could not be read (`inputEntry`):
 *
 * | Lists so far came from stdin | An entry named `-`                  |
 * |------------------------------|-------------------------------------|
 * | "no"                         | is read from standard input         |
 * | "unknown"                    | `FAILED open or read`; exit 1       |
 * | "yes"                        | is a badly formatted line, as GNU   |
 *
 * === What is said ===
 *
 * | Stream | Line                                     | Silenced by         |
 * |--------|------------------------------------------|---------------------|
 * | out    | `name: OK`                               | --quiet, --status   |
 * | out    | `name: FAILED`                           | --status            |
 * | out    | `name: FAILED open or read`              | --status            |
 * | err    | `tool: name: reason` (cannot read)       | never, as in GNU    |
 * | err    | `tool: WARNING: N ...` (three summaries) | --status            |
 *
 * This module opens nothing itself: the consumer hands it the reader
 * (`EntrySource.readFile`), so it has no authority it was not given.
 *
 * @module checksum-check
 */

import { isUtf8 } from "node:buffer";
import { reportBytes, shownBytes } from "./checksum-names.js";
import { printable, type StdinAnswer, type ToolHost } from "./tool-io.js";

/** What tells `md5sum` from `sha256sum`. */
export interface Checksum {
  tool: string;
  /** The digest's name, as the `-w` warning spells it. */
  label: string;
  /** A list line; `filename` is a byte string. Null if badly formatted. */
  parse(line: string): { hash: string; filename: string } | null;
  digest(data: Buffer): string;
}

export interface CheckOptions {
  quiet: boolean;
  statusOnly: boolean;
  strict: boolean;
  warn: boolean;
}

/** What the files an entry names are read from. */
export interface EntrySource {
  /** All of the file with exactly these name bytes, or a thrown error. */
  readFile: (name: Buffer) => Buffer;
  /**
   * Standard input, for an entry named `-`: null from it means the read
   * failed (and has been reported). Without it, such a line is badly
   * formatted: a list was read from standard input.
   */
  readInput?: () => Buffer | null;
  /** Whether a path's bytes reach the filesystem as they are. */
  bytePaths?: boolean;
}

export type CheckIo = Pick<ToolHost, "stdout" | "stderr">;

/**
 * The usual names of standard input. `ToolHost.isStandardInput` finds any
 * spelling by identity; these hold even where identity cannot be asked.
 */
function isInputSpelling(path: string): boolean {
  return /^\/(dev\/stdin|dev\/fd\/0|proc\/self\/fd\/0)$/.test(path);
}

/**
 * Has any list so far come from standard input? `seen` covers the earlier
 * lists, `file` is the next. It only ever moves up: "no" < "unknown" < "yes",
 * because what was used up stays used up. The usual spellings need no
 * identity, so they are "yes" even where the host cannot tell.
 */
export function listFromInput(
  seen: StdinAnswer,
  file: string,
  host: Pick<ToolHost, "isStandardInput">,
): StdinAnswer {
  if (seen === "yes" || file === "-" || isInputSpelling(file)) return "yes";
  const answer = host.isStandardInput(file);
  return answer === "no" ? seen : answer;
}

/**
 * The `EntrySource.readInput` that goes with that answer (see the table
 * above). The reason for not reading goes to stderr even under `--status`,
 * like any other read error.
 *
 * @param read - Reads standard input; only used when the answer is "no".
 */
export function inputEntry(
  tool: string,
  seen: StdinAnswer,
  io: CheckIo,
  read: () => Buffer | null,
): EntrySource["readInput"] {
  if (seen === "yes") return undefined;
  if (seen === "no") return read;
  return () => {
    io.stderr.write(`${tool}: -: cannot tell whether the list is standard input\n`);
    return null;
  };
}

/** The words for the errors a listed file is likely to give. */
const REASONS: Record<string, string> = {
  ENOENT: "No such file or directory",
  EACCES: "Permission denied",
  EISDIR: "Is a directory",
  ENOTDIR: "Not a directory",
  ERR_INVALID_ARG_VALUE: "Invalid argument", // a NUL in the name
};

/** GNU's summary line: "1 line is ...", "2 lines are ...". */
function warning(tool: string, count: number, one: string, many: string): string {
  return `${tool}: WARNING: ${count} ${count === 1 ? one : many}\n`;
}

/**
 * Check every line of a list.
 *
 * As in GNU, a line starting with `#` is a comment, an empty line is nothing,
 * and a line may end in CRLF. A list with no properly formatted line at all is
 * a failure even under `--status`: nothing was verified, and an empty or
 * truncated list must not pass for a good one.
 *
 * @param list     - The list, as a byte string.
 * @param listName - What to call the list if it has no checksum in it.
 * @returns True if every listed file was read and matched.
 */
export function checkList(
  kind: Checksum,
  list: string,
  options: CheckOptions,
  io: CheckIo,
  listName: string,
  source: EntrySource,
): boolean {
  const { tool } = kind;
  const { quiet, statusOnly, strict, warn } = options;
  let checked = 0;
  let improper = 0;
  let unreadable = 0;
  let mismatched = 0;

  const report = (name: Buffer, outcome: string): void => {
    if (!statusOnly) io.stdout.write(`${reportBytes(name)}: ${outcome}\n`);
  };

  /**
   * The bytes a listed name stands for, or null (and the reason said) if they
   * cannot be had. It is never some other file's bytes.
   */
  const read = (name: Buffer, isInput: boolean): Buffer | null => {
    // `readInput` reports its own failure.
    if (isInput) return source.readInput!();
    let reason: string;
    if (!source.bytePaths && !isUtf8(name)) {
      reason = "name is not valid UTF-8";
    } else {
      try {
        return source.readFile(name);
      } catch (err: unknown) {
        const { code, message } = err as NodeJS.ErrnoException;
        reason = REASONS[code ?? ""] ?? printable(message);
      }
    }
    io.stderr.write(`${tool}: ${shownBytes(name)}: ${reason}\n`);
    return null;
  };

  for (const raw of list.split("\n")) {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    if (line === "" || line.startsWith("#")) continue;

    const parsed = kind.parse(line);
    const isInput = parsed?.filename === "-";
    if (!parsed || (isInput && !source.readInput)) {
      improper++;
      if (warn && !statusOnly) {
        io.stderr.write(
          `${tool}: ${shownBytes(Buffer.from(line, "latin1"))}: ` +
            `improperly formatted ${kind.label} checksum line\n`,
        );
      }
      continue;
    }
    checked++;

    const name = Buffer.from(parsed.filename, "latin1");
    const data = read(name, isInput);
    if (data === null) {
      unreadable++;
      report(name, "FAILED open or read");
    } else if (kind.digest(data) !== parsed.hash) {
      mismatched++;
      report(name, "FAILED");
    } else if (!quiet) {
      report(name, "OK");
    }
  }

  if (checked === 0) {
    io.stderr.write(`${tool}: ${printable(listName)}: no properly formatted checksum lines found\n`);
    return false;
  }

  if (!statusOnly) {
    if (improper > 0) {
      io.stderr.write(
        warning(tool, improper, "line is improperly formatted", "lines are improperly formatted"),
      );
    }
    if (unreadable > 0) {
      io.stderr.write(
        warning(tool, unreadable, "listed file could not be read", "listed files could not be read"),
      );
    }
    if (mismatched > 0) {
      io.stderr.write(
        warning(tool, mismatched, "computed checksum did NOT match", "computed checksums did NOT match"),
      );
    }
  }

  return unreadable === 0 && mismatched === 0 && !(strict && improper > 0);
}
