/**
 * The only thing the preview coordinator needs from "time".
 *
 * Why this file exists
 * --------------------
 * Preview debouncing is a timer problem: when the author types, we wait
 * `debounceMs` of quiet before building, and every new keystroke restarts the
 * wait.  The coordinator therefore needs exactly two powers:
 *
 *   1. "call me back in N milliseconds"   -> `setTimeout`
 *   2. "never mind, forget that callback" -> `clearTimeout`
 *
 * It does NOT read the wall clock, it does not need intervals, and it does
 * not care what kind of object the host uses to identify a pending timer.
 * So that is all this interface contains.  A contract shaped by the consumer
 * stays small enough to fake in twenty lines (see `tests/manual-scheduler.ts`)
 * and small enough to review as an authority grant: holding a `Scheduler`
 * lets you wait, and nothing else.
 *
 * Dependency inversion, in one picture
 * ------------------------------------
 *
 *     application boundary            reusable core               tests
 *     --------------------            -------------               -----
 *     createSystemScheduler() ----+
 *     (wraps globalThis.setTimeout)|--> createAuthoringPreview({ scheduler })
 *                                  |         depends only on `Scheduler`
 *     ManualScheduler (virtual) ---+
 *
 * The core never names a global timer, so a test never has to patch one.
 * There is no `vi.useFakeTimers()`; the test simply hands in a fake that
 * implements this interface and moves its virtual time forward by hand.
 */

declare const timerHandleBrand: unique symbol;

/**
 * An opaque receipt for one pending callback.
 *
 * Node returns an object, browsers return a number, a fake may return
 * anything.  The coordinator only stores the receipt and hands it back to
 * `clearTimeout`; the brand stops callers from inventing one or inspecting it.
 */
export interface TimerHandle {
  readonly [timerHandleBrand]: true;
}

/**
 * A consumer-shaped timer service.
 *
 * Semantics the coordinator relies on, and every implementation must honour:
 *
 *  - `setTimeout(fn, ms)` runs `fn` at most once, no sooner than `ms`
 *    milliseconds from now, and never synchronously inside the call.
 *  - `clearTimeout(handle)` guarantees `fn` will not run afterwards if it has
 *    not run yet.  Clearing a handle that already fired is harmless.
 */
export interface Scheduler {
  setTimeout(callback: () => void, delayMs: number): TimerHandle;
  clearTimeout(handle: TimerHandle): void;
}
