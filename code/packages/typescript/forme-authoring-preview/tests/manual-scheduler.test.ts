/**
 * The fake is test infrastructure, so it gets its own tests: a wrong fake
 * would make every coordinator test pass or fail for the wrong reason.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { ManualScheduler } from "./manual-scheduler.js";

describe("ManualScheduler", () => {
  it("starts at virtual time zero with nothing pending", () => {
    const scheduler = new ManualScheduler();
    expect(scheduler.now()).toBe(0);
    expect(scheduler.pending()).toBe(0);
  });

  it("runs due callbacks in time order, ties in scheduling order", () => {
    const scheduler = new ManualScheduler();
    const ran: string[] = [];
    scheduler.setTimeout(() => ran.push("late"), 30);
    scheduler.setTimeout(() => ran.push("tie-a"), 10);
    scheduler.setTimeout(() => ran.push("tie-b"), 10);
    scheduler.setTimeout(() => ran.push("early"), 5);
    scheduler.advance(9);
    expect(ran).toEqual(["early"]);
    expect(scheduler.pending()).toBe(3);
    scheduler.advance(100);
    expect(ran).toEqual(["early", "tie-a", "tie-b", "late"]);
    expect(scheduler.pending()).toBe(0);
    expect(scheduler.now()).toBe(109);
  });

  it("never runs a cleared callback, and clearing twice is harmless", () => {
    const scheduler = new ManualScheduler();
    const ran: string[] = [];
    const handle = scheduler.setTimeout(() => ran.push("cleared"), 10);
    scheduler.clearTimeout(handle);
    scheduler.clearTimeout(handle);
    scheduler.advance(50);
    expect(ran).toEqual([]);
  });

  it("lets a callback schedule follow-up timers inside the window being advanced", () => {
    const scheduler = new ManualScheduler();
    const times: number[] = [];
    scheduler.setTimeout(() => {
      times.push(scheduler.now());
      scheduler.setTimeout(() => times.push(scheduler.now()), 5);
    }, 10);
    scheduler.advance(20);
    expect(times).toEqual([10, 15]);
  });

  it("runPending runs what is pending now but not timers created by those callbacks beyond it", () => {
    const scheduler = new ManualScheduler();
    const ran: string[] = [];
    scheduler.setTimeout(() => {
      ran.push("first");
      scheduler.setTimeout(() => ran.push("follow-up"), 1_000);
    }, 10);
    scheduler.runPending();
    expect(ran).toEqual(["first"]);
    expect(scheduler.pending()).toBe(1);
  });

  it("treats a negative delay as due immediately but never synchronously", () => {
    const scheduler = new ManualScheduler();
    const ran: string[] = [];
    scheduler.setTimeout(() => ran.push("now"), -5);
    expect(ran).toEqual([]);
    scheduler.advance(0);
    expect(ran).toEqual(["now"]);
  });
});
