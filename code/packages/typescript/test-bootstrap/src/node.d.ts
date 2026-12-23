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

declare module "node:fs" {
  export function readFileSync(path: string, options?: { encoding?: string; flag?: string } | string): string;
  export function existsSync(path: string): boolean;
}

declare module "node:path" {
  export function dirname(p: string): string;
  export function resolve(...paths: string[]): string;
  export function join(...paths: string[]): string;
}

declare module "node:url" {
  export function fileURLToPath(url: string | URL): string;
}

declare module "node:process" {
  export const argv: string[];
  export const env: Record<string, string | undefined>;
  export function cwd(): string;
  export function exit(code?: number): never;
}
