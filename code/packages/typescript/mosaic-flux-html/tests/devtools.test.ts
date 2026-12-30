// devtools.test.ts
//
// Every transport is chosen from an injected DevToolsHost, so these tests
// hand the middleware fakes and never touch a global.

import { describe, it, expect, fn } from "@coding-adventures/test-bootstrap";
import { devToolsMiddleware, type DevToolsSocket } from "../src/devtools.js";
import type { MosaicAction } from "../src/action.js";

interface S {
  v: number;
}

class Bump implements MosaicAction<S> {
  apply(s: S): S {
    return { v: s.v + 1 };
  }
}

class Payloaded implements MosaicAction<S> {
  readonly _private = "hidden";
  constructor(
    public readonly amount: number,
    public readonly tag: string,
  ) {}
  apply(s: S): S {
    return { v: s.v + this.amount };
  }
}

const windowHost = () => {
  const postMessage = fn();
  return { postMessage, host: { window: { postMessage } } };
};

/** A socket whose "open" moment the test controls. */
class FakeSocket implements DevToolsSocket {
  static last: FakeSocket;
  readyState = 0;
  sent: string[] = [];
  failSend = false;
  listeners = new Map<string, () => void>();
  constructor(readonly url: string) {
    FakeSocket.last = this;
  }
  addEventListener(type: "open" | "error", listener: () => void): void {
    this.listeners.set(type, listener);
  }
  send(data: string): void {
    if (this.failSend) throw new Error("closed");
    this.sent.push(data);
  }
  open(): void {
    this.readyState = 1;
    this.listeners.get("open")?.();
  }
}

describe("devToolsMiddleware (postMessage path)", () => {
  it("returns a callable middleware", () => {
    expect(typeof devToolsMiddleware<S>()).toBe("function");
  });

  it("publishes action events via postMessage", () => {
    const { postMessage, host } = windowHost();
    devToolsMiddleware<S>({}, host)(new Bump(), { v: 0 }, { v: 1 });
    expect(postMessage).toHaveBeenCalledTimes(1);
    const [arg, origin] = postMessage.mock.calls[0] ?? [];
    expect(origin).toBe("*");
    expect(arg).toMatchObject({
      source: "mosaic-flux-devtools",
      payload: { kind: "action", actionType: "Bump", storeName: "default" },
    });
  });

  it("extracts payload from action instance, skipping _ fields", () => {
    const { postMessage, host } = windowHost();
    devToolsMiddleware<S>({}, host)(new Payloaded(42, "t"), { v: 0 }, { v: 42 });
    const [arg] = postMessage.mock.calls[0] ?? [];
    const payload = (arg as { payload: { actionPayload: Record<string, unknown> } })
      .payload.actionPayload;
    expect(payload).toEqual({ amount: 42, tag: "t" });
  });

  it("survives postMessage failure", () => {
    const { postMessage, host } = windowHost();
    postMessage.mockImplementation(() => {
      throw new Error("clone");
    });
    const m = devToolsMiddleware<S>({}, host);
    expect(() => m(new Bump(), { v: 0 }, { v: 1 })).not.toThrow();
  });

  it("respects custom storeName", () => {
    const { postMessage, host } = windowHost();
    devToolsMiddleware<S>({ storeName: "my-store" }, host)(new Bump(), { v: 0 }, { v: 1 });
    const [arg] = postMessage.mock.calls[0] ?? [];
    expect((arg as { payload: { storeName: string } }).payload.storeName).toBe(
      "my-store",
    );
  });

  it("measures duration with the injected clock", () => {
    const { postMessage, host } = windowHost();
    let t = 0;
    const clocked = { ...host, performance: { now: () => (t += 2) } };
    devToolsMiddleware<S>({}, clocked)(new Bump(), { v: 0 }, { v: 1 });
    const [arg] = postMessage.mock.calls[0] ?? [];
    expect((arg as { payload: { durationUs: number } }).payload.durationUs).toBe(2000);
  });
});

describe("devToolsMiddleware (WebSocket fallback)", () => {
  it("queues until the socket opens, then sends directly", () => {
    const m = devToolsMiddleware<S>({ ws: true }, { WebSocket: FakeSocket });
    const socket = FakeSocket.last;
    expect(socket.url).toBe("ws://localhost:9229");
    m(new Bump(), { v: 0 }, { v: 1 });
    expect(socket.sent).toHaveLength(0);
    socket.open();
    expect(socket.sent).toHaveLength(1);
    m(new Bump(), { v: 1 }, { v: 2 });
    expect(socket.sent).toHaveLength(2);
    expect(JSON.parse(socket.sent[1]!)).toMatchObject({ nextState: { v: 2 } });
  });

  it("ignores send failures and socket errors", () => {
    const m = devToolsMiddleware<S>({ ws: true }, { WebSocket: FakeSocket });
    const socket = FakeSocket.last;
    socket.open();
    socket.failSend = true;
    expect(() => socket.listeners.get("error")?.()).not.toThrow();
    expect(() => m(new Bump(), { v: 0 }, { v: 1 })).not.toThrow();
  });

  it("survives a constructor that throws", () => {
    class Refused extends FakeSocket {
      constructor(url: string) {
        super(url);
        throw new Error("refused");
      }
    }
    const m = devToolsMiddleware<S>({ ws: true }, { WebSocket: Refused });
    expect(() => m(new Bump(), { v: 0 }, { v: 1 })).not.toThrow();
  });

  it("does not open a socket unless ws is requested", () => {
    const Socket = fn();
    const m = devToolsMiddleware<S>({}, { WebSocket: Socket as unknown as typeof FakeSocket });
    expect(() => m(new Bump(), { v: 0 }, { v: 1 })).not.toThrow();
    expect(Socket).not.toHaveBeenCalled();
  });
});
