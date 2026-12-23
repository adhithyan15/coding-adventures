declare module "node:test" {
  type Body = (...args: never[]) => void | Promise<void>;
  interface Options { timeout?: number; skip?: boolean | string; todo?: boolean | string; only?: boolean }
  interface Definer {
    (name: string, fn?: Body): void;
    (name: string, options: Options, fn?: Body): void;
    skip: Definer;
    only: Definer;
    todo: Definer;
  }
  export const describe: Definer;
  export const it: Definer;
  export const test: Definer;
  export function beforeEach(fn: () => void | Promise<void>): void;
  export function afterEach(fn: () => void | Promise<void>): void;
  export function before(fn: () => void | Promise<void>): void;
  export function after(fn: () => void | Promise<void>): void;

  const nodeTest: {
    describe: Definer;
    it: Definer;
    test: Definer;
    beforeEach: typeof beforeEach;
    afterEach: typeof afterEach;
    before: typeof before;
    after: typeof after;
  };

  export default nodeTest;
}

declare module "node:async_hooks" {
  export class AsyncLocalStorage<T> {
    getStore(): T | undefined;
    run<R>(store: T, callback: () => R): R;
  }
  export function executionAsyncId(): number;
  export function createHook(callbacks: {
    init(asyncId: number, type: string): void;
  }): { enable(): unknown };
}
