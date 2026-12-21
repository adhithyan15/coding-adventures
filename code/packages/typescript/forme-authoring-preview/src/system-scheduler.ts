/**
 * The real `Scheduler`, for the application boundary only.
 *
 * `createAuthoringPreview` is reusable code, so it never reaches for the
 * ambient `setTimeout` itself (CLAUDE.md rules 16-17).  Something has to
 * touch the real clock eventually, and this module is that something: it
 * is the single place in the package that names the global timer functions.
 * A program's entry point imports it and passes the result in explicitly:
 *
 *     const preview = createAuthoringPreview({
 *       orchestrator, materializer, publisher,
 *       scheduler: createSystemScheduler(),
 *     });
 *
 * Library code and tests must not import this file; tests pass a
 * `ManualScheduler` instead.
 */

import type { Scheduler, TimerHandle } from "./scheduler.js";

/**
 * Wrap the host's `setTimeout`/`clearTimeout`.
 *
 * The globals are looked up when the scheduler is created (the boundary
 * decision is made once, at wiring time) and called through `globalThis` so
 * the implementation works unchanged in Node, Electron and browsers.
 * Handles are cast to the opaque `TimerHandle`: the wrapper returns exactly
 * what the host gave us and hands exactly that back to `clearTimeout`.
 */
export function createSystemScheduler(): Scheduler {
  const hostSetTimeout = globalThis.setTimeout.bind(globalThis);
  const hostClearTimeout = globalThis.clearTimeout.bind(globalThis);
  return {
    setTimeout(callback, delayMs) {
      return hostSetTimeout(callback, delayMs) as unknown as TimerHandle;
    },
    clearTimeout(handle) {
      hostClearTimeout(handle as unknown as Parameters<typeof clearTimeout>[0]);
    },
  };
}
