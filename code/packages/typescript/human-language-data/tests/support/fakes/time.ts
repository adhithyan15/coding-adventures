/**
 * Fakes for `Scheduler`, `Clock` and `TempNames` (HLD01 section 4.2). No real
 * timer is started and no real time is read: the test is the only source of
 * both, so "20 seconds later" costs nothing and happens when the test says.
 */
import type { Clock, Scheduler, TempNames } from "../../../src/ports.js";

export interface ScheduledTask {
  readonly ms: number;
  readonly dueMs: number;
  cancelled: boolean;
  fired: boolean;
  /**
   * Run the callback now, **even if cancelled**. That models the race in the
   * fault table: a deadline that fires after `close` (CWE-362).
   */
  fire(): void;
}

export interface FakeScheduler extends Scheduler {
  readonly tasks: readonly ScheduledTask[];
  /** Tasks neither cancelled nor fired. */
  pending(): ScheduledTask[];
  /** Move virtual time forward, firing what falls due in due-time order. */
  advance(ms: number): void;
}

export function fakeScheduler(): FakeScheduler {
  const tasks: ScheduledTask[] = [];
  let now = 0;
  const pending = (): ScheduledTask[] => tasks.filter((t) => !t.cancelled && !t.fired);
  return {
    tasks,
    pending,
    schedule(ms, fn) {
      const task: ScheduledTask = {
        ms,
        dueMs: now + ms,
        cancelled: false,
        fired: false,
        fire() {
          task.fired = true;
          fn();
        },
      };
      tasks.push(task);
      return {
        cancel() {
          task.cancelled = true;
        },
      };
    },
    advance(ms) {
      const end = now + ms;
      // Re-scan after every callback: it may schedule or cancel other tasks.
      for (;;) {
        const next = pending()
          .filter((t) => t.dueMs <= end)
          .sort((a, b) => a.dueMs - b.dueMs)[0];
        if (next === undefined) break;
        now = next.dueMs;
        next.fire();
      }
      now = end;
    },
  };
}

/** A clock the test sets; `jump` may go backward (the fault table needs it). */
export interface FakeClock extends Clock {
  jump(deltaMs: number): void;
}

export function fakeClock(startMs = 1_000_000): FakeClock {
  let now = startMs;
  return {
    nowMs: () => now,
    jump(deltaMs) {
      now += deltaMs;
    },
  };
}

/**
 * Predictable temp names. Passing `names` scripts them, so a test can force a
 * collision with an existing file; running out is an error, never a repeat.
 */
export function fakeTempNames(names?: readonly string[]): TempNames {
  let used = 0;
  return {
    next() {
      const index = used++;
      if (names === undefined) return `tmp-${index}`;
      const name = names[index];
      if (name === undefined) throw new Error("fake temp names: script exhausted");
      return name;
    },
  };
}
