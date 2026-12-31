// devtools.ts — DevTools protocol middleware for browser hosts.

import type { MosaicAction } from "./action.js";
import type { Middleware } from "./middleware.js";

export interface ActionEvent<State> {
  kind: "action";
  ts: number;
  actionType: string;
  actionPayload: Record<string, unknown>;
  prevState: State;
  nextState: State;
  durationUs: number;
}

export interface SubscriptionEvent {
  kind: "subscription";
  ts: number;
  componentId: string;
  slots: ReadonlyArray<string>;
  rendered: boolean;
}

export type DevToolsEvent<State> = ActionEvent<State> | SubscriptionEvent;

export interface DevToolsOptions {
  ws?: boolean;
  storeName?: string;
}

/** The slice of a WebSocket the fallback sink uses. */
export interface DevToolsSocket {
  readonly readyState: number;
  addEventListener(type: "open" | "error", listener: () => void): void;
  send(data: string): void;
}

/**
 * The ambient facilities the middleware may use, each optional.
 *
 * The application boundary gets the real ones by default (`globalThis`
 * has exactly these names). Tests pass an object of fakes, so no global
 * is ever replaced:
 *
 *   window      → preferred channel (a browser extension listens)
 *   WebSocket   → opt-in fallback, only when there is no window
 *   performance → high-resolution clock, else Date.now()
 */
export interface DevToolsHost {
  readonly window?: {
    postMessage?: (message: unknown, targetOrigin: string) => void;
  };
  readonly WebSocket?: new (url: string) => DevToolsSocket;
  readonly performance?: { now?: () => number };
}

/** WebSocket.OPEN, fixed by the WebSocket standard. */
const SOCKET_OPEN = 1;

export function devToolsMiddleware<State>(
  options: DevToolsOptions = {},
  host: DevToolsHost = globalThis as unknown as DevToolsHost,
): Middleware<State> {
  const sink = makeSink<State>(options, host);
  const storeName = options.storeName ?? "default";
  return (action, prevState, nextState) => {
    const t0 = now(host);
    const event: ActionEvent<State> = {
      kind: "action",
      ts: Date.now(),
      actionType: action.constructor.name,
      actionPayload: extractPayload(action),
      prevState,
      nextState,
      durationUs: Math.round((now(host) - t0) * 1000),
    };
    sink.publish({ ...event, storeName } as ActionEvent<State> & {
      storeName: string;
    });
  };
}

interface Sink<State> {
  publish(event: DevToolsEvent<State> & { storeName: string }): void;
}

function makeSink<State>(
  options: DevToolsOptions,
  host: DevToolsHost,
): Sink<State> {
  const target = host.window;
  if (target !== undefined && typeof target.postMessage === "function") {
    return new PostMessageSink<State>(target);
  }
  if (options.ws && host.WebSocket !== undefined) {
    return new WebSocketSink<State>(host.WebSocket, "ws://localhost:9229");
  }
  return new NoopSink<State>();
}

class PostMessageSink<State> implements Sink<State> {
  readonly #target: NonNullable<DevToolsHost["window"]>;

  constructor(target: NonNullable<DevToolsHost["window"]>) {
    this.#target = target;
  }

  publish(event: DevToolsEvent<State> & { storeName: string }): void {
    try {
      this.#target.postMessage?.(
        { source: "mosaic-flux-devtools", payload: event },
        "*",
      );
    } catch {
      /* dev-only sink; ignore non-cloneable payloads */
    }
  }
}

class WebSocketSink<State> implements Sink<State> {
  #ws: DevToolsSocket | null = null;
  #queue: Array<DevToolsEvent<State> & { storeName: string }> = [];

  constructor(Socket: new (url: string) => DevToolsSocket, url: string) {
    try {
      this.#ws = new Socket(url);
      this.#ws.addEventListener("open", () => {
        for (const event of this.#queue) {
          this.#sendNow(event);
        }
        this.#queue = [];
      });
      this.#ws.addEventListener("error", () => {
        /* fail silently in dev */
      });
    } catch {
      this.#ws = null;
    }
  }

  publish(event: DevToolsEvent<State> & { storeName: string }): void {
    if (this.#ws?.readyState === SOCKET_OPEN) {
      this.#sendNow(event);
    } else {
      this.#queue.push(event);
    }
  }

  #sendNow(event: DevToolsEvent<State> & { storeName: string }): void {
    try {
      this.#ws?.send(JSON.stringify(event));
    } catch {
      /* ignore */
    }
  }
}

class NoopSink<State> implements Sink<State> {
  publish(_event: DevToolsEvent<State> & { storeName: string }): void {
    /* no-op */
  }
}

function extractPayload(action: MosaicAction<unknown>): Record<string, unknown> {
  const payload: Record<string, unknown> = {};
  for (const key of Object.keys(action)) {
    if (key.startsWith("_")) continue;
    payload[key] = (action as unknown as Record<string, unknown>)[key];
  }
  return payload;
}

function now(host: DevToolsHost): number {
  return host.performance?.now?.() ?? Date.now();
}
