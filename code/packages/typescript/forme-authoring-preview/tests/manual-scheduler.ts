/**
 * ManualScheduler: a deterministic fake of the `Scheduler` interface.
 *
 * It owns a virtual clock that starts at 0 and only moves when a test calls
 * `advance(ms)`.  Nothing here touches `globalThis.setTimeout`, `Date` or any
 * other host service: it is a plain in-memory implementation of the same
 * contract the real scheduler fulfils, which is exactly what dependency
 * inversion buys us.
 *
 * Ordering rules (the same ones a real event loop gives you):
 *  - callbacks run in order of due time;
 *  - callbacks due at the same instant run in the order they were scheduled;
 *  - while `advance` runs, the virtual clock reads each callback's own due
 *    time, and a callback may schedule or cancel further timers, which are
 *    honoured if they fall inside the window being advanced.
 */

import type { Scheduler, TimerHandle } from "../src/scheduler.js";

interface Entry {
  readonly id: number;
  readonly dueAt: number;
  readonly callback: () => void;
}

export class ManualScheduler implements Scheduler {
  private clock = 0;
  private nextId = 1;
  private readonly entries = new Map<number, Entry>();

  /** Current virtual time in milliseconds. */
  now(): number {
    return this.clock;
  }

  setTimeout(callback: () => void, delayMs: number): TimerHandle {
    const id = this.nextId++;
    this.entries.set(id, { id, dueAt: this.clock + Math.max(0, delayMs), callback });
    return id as unknown as TimerHandle;
  }

  clearTimeout(handle: TimerHandle): void {
    this.entries.delete(handle as unknown as number);
  }

  /** Number of timers that are scheduled and have neither fired nor been cleared. */
  pending(): number {
    return this.entries.size;
  }

  /** Move virtual time forward by `ms`, running every callback that becomes due. */
  advance(ms: number): void {
    const target = this.clock + ms;
    for (;;) {
      const next = this.earliestDueBy(target);
      if (next === null) break;
      this.entries.delete(next.id);
      this.clock = next.dueAt;
      next.callback();
    }
    this.clock = target;
  }

  /** Advance just far enough to run everything pending right now (not timers those callbacks create later). */
  runPending(): void {
    let latest = this.clock;
    for (const entry of this.entries.values()) latest = Math.max(latest, entry.dueAt);
    this.advance(latest - this.clock);
  }

  private earliestDueBy(limit: number): Entry | null {
    let best: Entry | null = null;
    for (const entry of this.entries.values()) {
      if (entry.dueAt > limit) continue;
      if (best === null || entry.dueAt < best.dueAt || (entry.dueAt === best.dueAt && entry.id < best.id)) best = entry;
    }
    return best;
  }
}
