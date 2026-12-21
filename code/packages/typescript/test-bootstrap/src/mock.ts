/**
 * Call-recording fakes: `fn()` and `spyOn()`.
 *
 * Policy (see README "Testing without module mocks or fake timers"):
 * these exist to build fake implementations of *injected interfaces* and to
 * check how components call each other.  There is deliberately no
 * module mocking, global stubbing or timer patching: code under test takes
 * its collaborators (filesystem, clock, DOM wrapper...) as parameters and the
 * test passes a fake through a factory.
 *
 * Every call also receives a number from one process-wide, strictly
 * increasing counter (`mock.invocationCallOrder`, like Jest's), so a test can
 * assert that spy A ran before spy B even though they are different objects.
 */

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type AnyFunction = (...args: any[]) => any;

export interface MockResult {
  type: "return" | "throw";
  value: unknown;
}

export interface MockState<T extends AnyFunction = AnyFunction> {
  calls: Parameters<T>[];
  results: MockResult[];
  /** `this` of each call, parallel to `calls`. */
  contexts: unknown[];
  /** Global sequence number of each call, parallel to `calls`. */
  invocationCallOrder: number[];
  readonly lastCall: Parameters<T> | undefined;
  /** Forget recorded calls (kept for earlier test-bootstrap releases). */
  clear(): void;
  /** Same as `mockReset()` (kept for earlier test-bootstrap releases). */
  reset(): void;
}

export interface Mock<T extends AnyFunction = AnyFunction> {
  (...args: Parameters<T>): ReturnType<T>;
  mock: MockState<T>;
  /** Forget calls/results; keep implementations. */
  mockClear(): this;
  /** Forget calls/results and queued once-values; back to the original implementation. */
  mockReset(): this;
  /** `mockReset()` plus, for a spy, put the original method back. */
  mockRestore(): this;
  mockImplementation(impl: (...args: Parameters<T>) => ReturnType<T>): this;
  mockImplementationOnce(impl: (...args: Parameters<T>) => ReturnType<T>): this;
  mockReturnValue(value: ReturnType<T>): this;
  mockReturnValueOnce(value: ReturnType<T>): this;
  mockResolvedValue(value: Awaited<ReturnType<T>>): this;
  mockResolvedValueOnce(value: Awaited<ReturnType<T>>): this;
  mockRejectedValue(reason: unknown): this;
  mockRejectedValueOnce(reason: unknown): this;
  getMockImplementation(): ((...args: Parameters<T>) => ReturnType<T>) | undefined;
}

/** Earlier releases typed `fn<Args, Return>`; still accepted. */
export type MockFn<Args extends unknown[], Return> = Mock<(...args: Args) => Return>;

let nextInvocation = 1;
const mocks = new WeakSet<object>();
const live = new Set<WeakRef<Mock>>();
const spies = new Set<WeakRef<Mock>>();

export function isMockFunction(value: unknown): value is Mock {
  return typeof value === "function" && mocks.has(value);
}

/** Identity helper so `vi.mocked(x)` call sites migrate mechanically. */
export function mocked<T>(value: T): T {
  return value;
}

function build<T extends AnyFunction>(initial: T | undefined, onRestore?: () => void): Mock<T> {
  const calls: Parameters<T>[] = [];
  const results: MockResult[] = [];
  const contexts: unknown[] = [];
  const order: number[] = [];
  let impl: AnyFunction | undefined = initial;
  const once: AnyFunction[] = [];

  const m = function (this: unknown, ...args: Parameters<T>): ReturnType<T> {
    calls.push(args);
    contexts.push(this);
    order.push(nextInvocation++);
    const f = once.length > 0 ? once.shift() : impl;
    try {
      const r = f ? f.apply(this, args) : undefined;
      results.push({ type: "return", value: r });
      return r;
    } catch (err) {
      results.push({ type: "throw", value: err });
      throw err;
    }
  } as Mock<T>;

  const clear = (): void => {
    calls.length = 0;
    results.length = 0;
    contexts.length = 0;
    order.length = 0;
  };
  const reset = (): void => {
    clear();
    once.length = 0;
    impl = initial;
  };

  m.mock = {
    calls,
    results,
    contexts,
    invocationCallOrder: order,
    get lastCall() {
      return calls.length > 0 ? calls[calls.length - 1] : undefined;
    },
    clear,
    reset,
  };
  m.mockClear = () => (clear(), m);
  m.mockReset = () => (reset(), m);
  m.mockRestore = () => {
    reset();
    onRestore?.();
    return m;
  };
  m.mockImplementation = (f) => ((impl = f), m);
  m.mockImplementationOnce = (f) => (once.push(f), m);
  m.mockReturnValue = (v) => ((impl = () => v), m);
  m.mockReturnValueOnce = (v) => (once.push(() => v), m);
  m.mockResolvedValue = (v) => ((impl = () => Promise.resolve(v)), m);
  m.mockResolvedValueOnce = (v) => (once.push(() => Promise.resolve(v)), m);
  m.mockRejectedValue = (e) => ((impl = () => Promise.reject(e)), m);
  m.mockRejectedValueOnce = (e) => (once.push(() => Promise.reject(e)), m);
  m.getMockImplementation = () => impl as ((...args: Parameters<T>) => ReturnType<T>) | undefined;

  mocks.add(m);
  live.add(new WeakRef(m as unknown as Mock));
  return m;
}

/** A recording function; with no implementation it returns `undefined`. */
export function fn<Args extends unknown[], Return>(impl?: (...args: Args) => Return): MockFn<Args, Return>;
export function fn<T extends AnyFunction = AnyFunction>(impl?: T): Mock<T>;
export function fn(impl?: AnyFunction): Mock {
  return build(impl);
}

/**
 * Replace `object[method]` with a recording wrapper that calls through to the
 * original until `mockImplementation` says otherwise.  Use it on an object you
 * were handed (an injected collaborator); `mockRestore()` puts it back.
 */
export function spyOn<O extends object, K extends keyof O & string>(
  object: O,
  method: K,
): Mock<O[K] extends AnyFunction ? O[K] : AnyFunction> {
  const original = (object as Record<string, unknown>)[method];
  if (typeof original !== "function") {
    throw new TypeError(`spyOn: ${method} is not a function`);
  }
  const own = Object.getOwnPropertyDescriptor(object, method);
  if (own && own.configurable === false) {
    throw new TypeError(
      `spyOn: ${method} is not configurable; inject the collaborator through an interface instead of spying on a frozen/module object`,
    );
  }
  const passthrough = function (this: unknown, ...args: unknown[]): unknown {
    return (original as AnyFunction).apply(this, args);
  };
  const spy = build(passthrough as AnyFunction, () => {
    // Only undo our own installation. If another spy has since replaced this
    // one, restoring here would remove that newer spy or, worse, re-install a
    // stale wrapper over the original.
    if ((object as Record<string, unknown>)[method] !== spy) return;
    if (own) Object.defineProperty(object, method, own);
    else delete (object as Record<string, unknown>)[method];
  });
  Object.defineProperty(object, method, {
    value: spy,
    writable: true,
    configurable: true,
    enumerable: own ? own.enumerable : false,
  });
  spies.add(new WeakRef(spy as unknown as Mock));
  return spy as never;
}

function each(set: Set<WeakRef<Mock>>, action: (m: Mock) => void): void {
  for (const ref of set) {
    const m = ref.deref();
    if (m === undefined) set.delete(ref);
    else action(m);
  }
}

export function clearAllMocks(): void {
  each(live, (m) => m.mockClear());
}
export function resetAllMocks(): void {
  each(live, (m) => m.mockReset());
}
/** Restores every `spyOn` spy (plain `fn()` mocks have nothing to restore). */
export function restoreAllMocks(): void {
  // Newest first: a method spied twice is unwound spy-by-spy back to the
  // original, like popping a stack.
  const stack: Mock[] = [];
  each(spies, (m) => stack.push(m));
  for (let i = stack.length - 1; i >= 0; i--) stack[i].mockRestore();
  spies.clear();
}

/**
 * `vi`-shaped namespace so a Vitest -> test-bootstrap migration is an import
 * change.  It exposes ONLY call recording; `vi.mock`, `vi.stubGlobal`,
 * `vi.stubEnv`, `vi.hoisted`, `vi.resetModules` and the fake-timer API are
 * intentionally absent so a migration that needs them fails to compile and gets
 * a dependency-injection refactor instead.
 */
export const vi = {
  fn,
  spyOn,
  isMockFunction,
  mocked,
  clearAllMocks,
  resetAllMocks,
  restoreAllMocks,
};

// CI-S16 R5: `vi` is a shared singleton; freeze it.  The per-call mock
// objects created by `fn()`/`spyOn()` are deliberately NOT frozen: tests
// configure them (`mockReturnValue`, ...).
Object.freeze(vi);

/**
 * Assert that the given spies were first called in the stated order: the
 * earliest call of each spy must come after the earliest call of the previous
 * one, and every spy must have been called.
 */
export function callOrderOk(spiesInOrder: readonly Mock[]): { ok: boolean; detail: string } {
  let prev = -1;
  for (let i = 0; i < spiesInOrder.length; i++) {
    const s = spiesInOrder[i];
    if (!isMockFunction(s)) return { ok: false, detail: `argument ${i} is not a mock function` };
    const first = s.mock.invocationCallOrder[0];
    if (first === undefined) return { ok: false, detail: `spy #${i} was never called` };
    if (first <= prev) return { ok: false, detail: `spy #${i} was first called before spy #${i - 1}` };
    prev = first;
  }
  return { ok: true, detail: "spies were called in order" };
}
