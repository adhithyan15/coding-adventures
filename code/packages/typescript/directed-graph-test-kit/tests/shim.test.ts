/**
 * shim.test.ts -- shimSuite runs each body once per schedule
 * ==========================================================
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { NodeNotFoundError } from "@coding-adventures/directed-graph";
import { DEFAULT_RANDOM_SCHEDULES, MANDATORY_SCHEDULES, ShimFailure, shimSuite, type Kit } from "../src/index.js";
import { normaliseSeed, schedulesFor, seedText } from "../src/seeds.js";
import { outcome, recorder } from "./support/recorder.js";

describe("shimSuite", () => {
  it("registers one test per shimTest, under the test's own name", () => {
    const r = recorder();
    const shimTest = shimSuite({ seed: 1, test: r.test });
    shimTest("one", () => {});
    shimTest("two", () => {});
    expect(r.names).toEqual(["one", "two"]);
    expect(Object.isFrozen(shimTest)).toBe(true);
  });

  it("runs the body under 8 mandatory and 3 random schedules, each with a fresh kit", async () => {
    const r = recorder();
    const seen: Kit[] = [];
    shimSuite({ seed: "s", test: r.test })("t", (kit) => { seen.push(kit); });
    expect(await outcome(r.body("t"))).toBe("passed");
    expect(MANDATORY_SCHEDULES + DEFAULT_RANDOM_SCHEDULES).toBe(11);
    expect(seen.map((k) => k.schedule)).toEqual(schedulesFor("t", normaliseSeed("s"), 3));
    expect(seen.map((k) => k.seed)).toEqual(seen.map((k) => seedText(k.schedule.seed)));
    expect(new Set(seen).size).toBe(11);
  });

  it("awaits an asynchronous body", async () => {
    const r = recorder();
    let finished = 0;
    shimSuite({ seed: 1, test: r.test })("t", async () => {
      await Promise.resolve();
      finished += 1;
    });
    await r.body("t")();
    expect(finished).toBe(11);
  });

  it("takes the number of random schedules", async () => {
    for (const [randomSchedules, runs] of [[0, 8], [32, 40]]) {
      const r = recorder();
      let count = 0;
      shimSuite({ seed: 1, test: r.test, randomSchedules })("t", () => { count += 1; });
      await r.body("t")();
      expect(count).toBe(runs);
    }
  });

  it("replays a single schedule", async () => {
    const r = recorder();
    const ran: number[] = [];
    shimSuite({ seed: 1, test: r.test, replay: 9 })("t", (kit) => { ran.push(kit.schedule.index); });
    await r.body("t")();
    expect(ran).toEqual([9]);
  });

  it("refuses bad options and bad tests", () => {
    const r = recorder();
    expect(() => shimSuite({ seed: 1, test: r.test, randomSchedules: -1 })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: r.test, randomSchedules: 1.5 })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: r.test, randomSchedules: "3" as never })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: r.test, randomSchedules: 2000 })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: r.test, replay: 11 })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: r.test, randomSchedules: 0, replay: 8 })).toThrow(RangeError);
    expect(() => shimSuite({ seed: 1, test: undefined as never })).toThrow(TypeError);
    expect(() => shimSuite({ seed: -1, test: r.test })).toThrow(RangeError);
    const shimTest = shimSuite({ seed: 1, test: r.test });
    expect(() => shimTest(3 as never, () => {})).toThrow(TypeError);
    expect(() => shimTest("t", undefined as never)).toThrow(TypeError);
  });
});

describe("a failing schedule", () => {
  /** Runs a body that throws `thrown` from schedule 3 on, and returns the failure. */
  async function failure(thrown: unknown): Promise<ShimFailure> {
    const r = recorder();
    shimSuite({ seed: 7, test: r.test })("the \"name\"", (kit) => {
      if (kit.schedule.index >= 3) throw thrown;
    });
    const result = await outcome(r.body("the \"name\""));
    if (!(result instanceof ShimFailure)) throw new Error("expected a ShimFailure");
    return result;
  }

  it("stops at the first failing schedule and says which, with its seed and a replay line", async () => {
    const cause = new Error("boom");
    const f = await failure(cause);
    expect(f.schedule.index).toBe(3);
    expect(f.testName).toBe("the \"name\"");
    expect(f.cause).toBe(cause);
    expect(f.name).toBe("ShimFailure");
    const seed = seedText(schedulesFor("the \"name\"", 7n, 3)[3].seed);
    expect(f.message).toBe(
      `directed-graph-test-kit: "the \\"name\\"" failed under schedule 3 of 11 ` +
        `(mandatory, seed ${seed}, meter extra-calls): Error: boom\n` +
        `  replay: shimSuite({ seed: <same seed>, test, replay: 3 }) runs schedule 3 alone`,
    );
  });

  it("names an uncaught contract error by its code, not its shattered text", async () => {
    expect((await failure(new NodeNotFoundError())).message).toContain("uncaught NODE_NOT_FOUND (DG-008)");
  });

  it("describes a thrown value that is no error without converting it", async () => {
    expect((await failure(null)).message).toContain("a thrown null");
    const hostile = { toString(): never { throw new Error("no"); } };
    expect((await failure(hostile)).message).toContain("a thrown object");
  });
});
