/**
 * unix-parser.ts -- The CLI Builder parser every tool here uses.
 *
 * === Why the tools need their own limits ===
 *
 * CLI Builder refuses a command line of more than 4096 arguments unless told
 * otherwise. That is a sensible default for most programs, and far too small
 * for a Unix tool: the shell expands a glob before the program starts, so
 *
 *     rm build/*.o
 *
 * in a large directory arrives as tens of thousands of arguments, and that is
 * ordinary use of `rm`, `ls`, `cat` and their like.
 *
 * The limits below follow what an operating system will pass to a new process
 * at all (`ARG_MAX`, 2 MiB on a typical Linux). They stay limits: the parser
 * still does bounded work. The other limits keep their defaults, among them
 * 32768 bytes for one argument, well above `PATH_MAX` (4096).
 *
 * One class rather than 56 copies of the numbers: a tool imports `Parser` from
 * here instead of from the library, and `tests/unix-parser.test.ts` checks that
 * every tool does.
 */

import { Parser as CliBuilderParser } from "@coding-adventures/cli-builder";

/** What a Unix tool accepts on its command line. */
export const UNIX_ARGV_LIMITS = Object.freeze({
  /** 128 Ki arguments after the program name. */
  maxArgs: 131072,
  /** 2 MiB for all of them together. */
  maxArgvBytes: 2097152,
});

/** CLI Builder's `Parser` with the limits above. */
export class Parser extends CliBuilderParser {
  constructor(specFilePath: string, argv: string[]) {
    super(specFilePath, argv, { limits: UNIX_ARGV_LIMITS });
  }
}
