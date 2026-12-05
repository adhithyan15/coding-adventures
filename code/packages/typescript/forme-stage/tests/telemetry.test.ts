/**
 * forme-stage — telemetry tests
 */

import { describe, it, expect, vi } from "@coding-adventures/test-bootstrap";
import {
  callbackTelemetryEmitter,
  noOpTelemetryEmitter,
} from "../src/index.js";

describe("noOpTelemetryEmitter", () => {
  it("drops every emit", () => {
    const e = noOpTelemetryEmitter();
    expect(() => e.emit("x", { a: 1 })).not.toThrow();
  });
});

describe("callbackTelemetryEmitter", () => {
  it("forwards every event to the sink", () => {
    const sink = vi.fn();
    const e = callbackTelemetryEmitter(sink);
    e.emit("a.b", { count: 1 });
    e.emit("c.d", {});
    expect(sink.mock.calls.length).toBe(2);
    expect(sink.mock.calls[0]).toEqual(["a.b", { count: 1 }]);
    expect(sink.mock.calls[1]).toEqual(["c.d", {}]);
  });
});
