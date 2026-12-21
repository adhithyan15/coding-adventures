// middleware.test.ts

import { describe, it, expect, fn } from "@coding-adventures/test-bootstrap";
import {
  composeMiddleware,
  loggerMiddleware,
  type Middleware,
} from "../src/middleware.js";
import type { MosaicAction } from "../src/action.js";

interface S {
  v: number;
}

class Bump implements MosaicAction<S> {
  apply(s: S): S {
    return { v: s.v + 1 };
  }
}

describe("composeMiddleware", () => {
  it("returns a no-op when the input array is empty", () => {
    const composed = composeMiddleware<S>([]);
    // Should not throw
    expect(() => composed(new Bump(), { v: 0 }, { v: 1 })).not.toThrow();
  });

  it("returns the single middleware verbatim when only one is provided", () => {
    const m: Middleware<S> = () => {};
    const composed = composeMiddleware<S>([m]);
    expect(composed).toBe(m);
  });

  it("runs middleware in registration order", () => {
    const calls: string[] = [];
    const composed = composeMiddleware<S>([
      () => calls.push("first"),
      () => calls.push("second"),
      () => calls.push("third"),
    ]);
    composed(new Bump(), { v: 0 }, { v: 1 });
    expect(calls).toEqual(["first", "second", "third"]);
  });

  it("isolates throwing middleware so subsequent middleware still run", () => {
    const calls: string[] = [];
    const log = { error: fn() };
    const composed = composeMiddleware<S>([
      () => calls.push("first"),
      () => {
        throw new Error("boom");
      },
      () => calls.push("third"),
    ], log);
    composed(new Bump(), { v: 0 }, { v: 1 });
    expect(calls).toEqual(["first", "third"]);
    expect(log.error).toHaveBeenCalledTimes(1);
    expect(log.error.mock.calls[0]?.[0]).toContain("middleware threw");
  });
});

function makeSink() {
  return { groupCollapsed: fn(), log: fn(), groupEnd: fn() };
}

describe("loggerMiddleware", () => {
  it("logs action class name + changed keys", () => {
    const sink = makeSink();
    const m = loggerMiddleware<S>(sink);
    m(new Bump(), { v: 0 }, { v: 1 });

    expect(sink.groupCollapsed).toHaveBeenCalledTimes(1);
    expect(sink.groupCollapsed.mock.calls[0]?.[0]).toContain("Bump");
    expect(sink.groupCollapsed.mock.calls[0]?.[0]).toContain("v"); // the changed key
    expect(sink.log).toHaveBeenCalledTimes(3);
    expect(sink.groupEnd).toHaveBeenCalledTimes(1);
  });

  it("reports '(none)' for no-op dispatches", () => {
    const sink = makeSink();
    const m = loggerMiddleware<S>(sink);
    m(new Bump(), { v: 0 }, { v: 0 });

    expect(sink.groupCollapsed.mock.calls[0]?.[0]).toContain("(none)");
  });

  it("treats non-object state as atomic", () => {
    const sink = makeSink();
    const m = loggerMiddleware<number>(sink);
    class NumberAction implements MosaicAction<number> {
      apply(n: number): number {
        return n + 1;
      }
    }
    m(new NumberAction(), 0, 1);

    expect(sink.groupCollapsed.mock.calls[0]?.[0]).toContain("<root>");
  });

  it("opens the group before logging and closes it last", () => {
    const order: string[] = [];
    const sink = {
      groupCollapsed: () => order.push("open"),
      log: () => order.push("log"),
      groupEnd: () => order.push("close"),
    };
    loggerMiddleware<S>(sink)(new Bump(), { v: 0 }, { v: 1 });
    expect(order).toEqual(["open", "log", "log", "log", "close"]);
  });
});
