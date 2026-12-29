/**
 * The node side of `never-pass`: the only file that imports
 * `node:async_hooks`.  It adapts node's tools to the small `AsyncHost`
 * interface that sabotage.ts asks for, and decides nothing.
 *
 * hand-written bridge; to be generated from Warrant capability contracts.
 */
import { AsyncLocalStorage, createHook, executionAsyncId } from "node:async_hooks";
import type { AsyncHost } from "./sabotage.js";

export const asyncHost: AsyncHost = Object.freeze({
  createStore: <T>() => new AsyncLocalStorage<T>(),
  executionId: () => executionAsyncId(),
  onResource(init: (id: number, type: string) => void): void {
    createHook({ init }).enable();
  },
});
