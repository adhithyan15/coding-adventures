/**
 * # The injected scheduler
 *
 * Two things in a browser happen *later*: a `MutationObserver` is told of
 * changes at the next microtask, and `requestAnimationFrame` runs a callback
 * before the next frame. Both need a queue that belongs to the host, and this
 * library takes nothing from the host (CLAUDE.md rule 17). So the creator of
 * an environment passes one in:
 *
 * ```text
 *   production wiring (the test runner)   queueMicrotask, a timer
 *   dom-env's own tests                   two arrays, run when the test says so
 * ```
 *
 * There is no default. Without a scheduler, `observe` and
 * `requestAnimationFrame` refuse: an observer that silently never fired would
 * let a test pass for the wrong reason.
 */

export interface DomEnvScheduler {
  /** Run `job` once, after the code now running has finished. */
  microtask(job: () => void): void;
  /**
   * Run `job` once, at the next frame, with the frame's time in milliseconds.
   * Returns a function that withdraws it.
   */
  frame(job: (time: number) => void): () => void;
}

/** The scheduler as the environment calls it. */
export type Scheduler = Readonly<DomEnvScheduler>;

/** Read each method once, and keep calling it on the object it came from. */
export function schedulerOf(given: DomEnvScheduler | undefined): Scheduler | null {
  if (given === undefined) return null;
  const object = typeof given === "object" && given !== null ? given : null;
  const microtask: unknown = object?.microtask;
  const frame: unknown = object?.frame;
  if (typeof microtask !== "function" || typeof frame !== "function") {
    throw new TypeError("options.scheduler must have microtask and frame methods");
  }
  return Object.freeze({
    microtask: Object.freeze((job: () => void): void => {
      Reflect.apply(microtask, object, [job]);
    }),
    frame: Object.freeze((job: (time: number) => void): (() => void) =>
      Reflect.apply(frame, object, [job]),
    ),
  });
}
Object.freeze(schedulerOf);
