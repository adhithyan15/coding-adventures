/**
 * Did the tests run?  `node --test` exits 0 for a file that is empty, holds
 * only skipped or todo tests, or ends its own process halfway.  A status of 0
 * then says "nothing failed", which is not "the tests passed" (CWE-754).
 *
 * So a second reporter, loaded into the `node --test` parent, listens to the
 * event stream.  When a test file's process finishes its tests, the stream
 * carries one `test:summary` naming the file.  A process that exits early
 * (by `exit` or `reallyExit`) sends none, so nothing inside the test
 * process has to be overridden to notice: the absence is the evidence.
 *
 *     file                                summary   completed (pass + fail)
 *     ----------------------------------  -------   -----------------------
 *     two tests                           yes       2
 *     only skip / todo, or only `describe`  yes     0
 *     empty, or exit() before the end     none      -
 *
 * The reporter writes one line per summary and a last line when the stream
 * ends.  Without that last line the record itself is incomplete.
 *
 * This guards against accident.  A hostile test runs with the user's authority
 * and can forge whatever it likes.
 */

/** Marks the reporter's lines among anything else the runner writes. */
export const VERDICT_PREFIX = "tf-verdict ";

/** The parts of a `node:test` reporter event that are read here. */
export interface RunnerEvent {
  readonly type: string;
  readonly data?: {
    readonly file?: string | undefined;
    readonly counts?: { readonly passed: number; readonly failed: number } | undefined;
  };
}

const record = (value: object): string => `${VERDICT_PREFIX}${JSON.stringify(value)}\n`;

/** The reporter.  The summary with no `file` is the total and is skipped. */
export async function* verdictLines(events: AsyncIterable<RunnerEvent>): AsyncGenerator<string> {
  for await (const event of events) {
    const file = event.data?.file;
    const counts = event.data?.counts;
    if (event.type !== "test:summary" || file === undefined || counts === undefined) continue;
    // Skipped and todo tests are counted apart, so they are not in this sum.
    yield record({ file, completed: counts.passed + counts.failed });
  }
  yield record({ end: true });
}

export interface Verdict {
  /** The last line arrived: the record is whole. */
  readonly complete: boolean;
  /** The files with at least one completed test. */
  readonly ran: ReadonlySet<string>;
}

/**
 * Read the records back.  `lines` are the reporter's, prefix included.  A line
 * that cannot be read proves nothing, so it is passed over.
 */
export function readVerdict(lines: readonly string[]): Verdict {
  let complete = false;
  const ran = new Set<string>();
  for (const line of lines) {
    let value: { file?: unknown; completed?: unknown; end?: unknown } | null;
    try {
      value = JSON.parse(line.slice(VERDICT_PREFIX.length));
    } catch {
      continue;
    }
    if (value?.end === true) complete = true;
    if (typeof value?.file === "string" && typeof value.completed === "number" && value.completed > 0) {
      ran.add(value.file);
    }
  }
  return { complete, ran };
}
