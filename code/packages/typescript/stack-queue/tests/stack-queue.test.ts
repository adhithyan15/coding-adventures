import assert from "node:assert/strict";
import test from "node:test";
import { Queue, Stack, type QueueStorage, type StackStorage } from "../src/index.js";

class ArrayStack<T> implements StackStorage<T> {
  values: T[] = [];
  get length(): number { return this.values.length; }
  push(value: T): void { this.values.push(value); }
  pop(): T | undefined { return this.values.pop(); }
  peek(): T | undefined { return this.values.at(-1); }
  clear(): void { this.values = []; }
  snapshot(): T[] { return this.values.slice().reverse(); }
}
class ArrayQueue<T> implements QueueStorage<T> {
  values: T[] = [];
  get length(): number { return this.values.length; }
  enqueue(value: T): void { this.values.push(value); }
  dequeue(): T | undefined { return this.values.shift(); }
  peek(): T | undefined { return this.values[0]; }
  clear(): void { this.values = []; }
  snapshot(): T[] { return this.values.slice(); }
}

function exhaustive(kind: "stack" | "queue", external: boolean): number {
  const steps = 6;
  const choices = [0, 1, 2, 3] as const; // insert, remove, peek, clear
  const run = (history: number[]): void => {
    const model: (number | undefined)[] = [];
    const storage = kind === "stack" ? (external ? new ArrayStack<number | undefined>() : undefined) : undefined;
    const stack = kind === "stack" ? new Stack<number | undefined>(storage as StackStorage<number | undefined> | undefined) : undefined;
    const qstorage = kind === "queue" ? (external ? new ArrayQueue<number | undefined>() : undefined) : undefined;
    const queue = kind === "queue" ? new Queue<number | undefined>(qstorage as QueueStorage<number | undefined> | undefined) : undefined;
    for (const [i, op] of history.entries()) {
      const value = i % 3 === 0 ? undefined : i;
      if (op === 0) { if (stack) stack.push(value); else queue!.enqueue(value); model.push(value); }
      else if (op === 1) {
        if (model.length === 0) assert.throws(() => stack ? stack.pop() : queue!.dequeue(), RangeError);
        else {
          const expected = kind === "stack" ? model.pop() : model.shift();
          assert.equal(stack ? stack.pop() : queue!.dequeue(), expected);
        }
      } else if (op === 2) {
        if (model.length === 0) assert.throws(() => stack ? stack.peek() : queue!.peek(), RangeError);
        else assert.equal(stack ? stack.peek() : queue!.peek(), kind === "stack" ? model.at(-1) : model[0]);
      } else { if (stack) stack.clear(); else queue!.clear(); model.length = 0; }
      const instance = stack ?? queue!;
      assert.equal(instance.len(), model.length);
      assert.equal(instance.isEmpty(), model.length === 0);
      assert.deepEqual([...instance], kind === "stack" ? model.slice().reverse() : model);
    }
  };
  const visit = (prefix: number[]): number => {
    if (prefix.length === steps) { run(prefix); return 1; }
    let histories = 0;
    for (const op of choices) histories += visit([...prefix, op]);
    return histories;
  };
  return visit([]);
}

test("built-in and injected storage match exhaustive short histories", () => {
  assert.equal(exhaustive("stack", false), 4_096);
  assert.equal(exhaustive("stack", true), 4_096);
  assert.equal(exhaustive("queue", false), 4_096);
  assert.equal(exhaustive("queue", true), 4_096);
});

test("iterators snapshot and facade does not expose its adapter", () => {
  const adapter = new ArrayQueue<number>();
  const queue = new Queue(adapter);
  queue.enqueue(1); queue.enqueue(2);
  const iterator = queue[Symbol.iterator]();
  adapter.enqueue(3);
  assert.deepEqual([...iterator], [1, 2]);
  assert.equal("storage" in queue, false);
  const stack = new Stack(new ArrayStack<number>());
  assert.equal("storage" in stack, false);
});

test("clear permits reuse and snapshots cannot mutate storage", () => {
  const stack = new Stack<number>();
  stack.push(1); stack.clear(); stack.push(2);
  const iter = stack[Symbol.iterator]();
  assert.equal(iter.next().value, 2);
  stack.push(3);
  assert.equal(iter.next().done, true);
  const queue = new Queue<number>();
  for (let i = 0; i < 32; i += 1) queue.enqueue(i);
  for (let i = 0; i < 20; i += 1) assert.equal(queue.dequeue(), i);
  for (let i = 32; i < 60; i += 1) queue.enqueue(i);
  assert.deepEqual([...queue], Array.from({ length: 40 }, (_, i) => i + 20));
  queue.clear(); queue.enqueue(99); assert.equal(queue.dequeue(), 99);
});

test("invalid and inconsistent adapters fail predictably", () => {
  const invalid: StackStorage<number> = {
    get length() { return -1; }, push() {}, pop() { return undefined; }, peek() { return undefined; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => new Stack(invalid), TypeError);
  const invalidQueue: QueueStorage<number> = {
    get length() { return Number.NaN; }, enqueue() {}, dequeue() { return undefined; }, peek() { return undefined; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => new Queue(invalidQueue), TypeError);
  const broken: StackStorage<number> = {
    length: 0, push() {}, pop() { return 1; }, peek() { return 1; }, clear() {}, snapshot() { return []; },
  };
  const stack = new Stack(broken);
  assert.throws(() => stack.push(1), /violated its length contract/);
  const brokenQueue: QueueStorage<number> = {
    length: 0, enqueue() {}, dequeue() { return undefined; }, peek() { return undefined; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => new Queue(brokenQueue).enqueue(1), /violated its length contract/);
  const wrongStackSnapshot: StackStorage<number> = {
    get length() { return 1; }, push() {}, pop() { return 1; }, peek() { return 1; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => [...new Stack(wrongStackSnapshot)], /stack storage snapshot length/);
  const wrongSnapshot: QueueStorage<number> = {
    get length() { return 1; }, enqueue() {}, dequeue() { return 1; }, peek() { return 1; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => [...new Queue(wrongSnapshot)], /snapshot length/);
  let stackMutations = 0;
  const fullStack: StackStorage<number> = {
    get length() { return Number.MAX_SAFE_INTEGER; },
    push() { stackMutations += 1; }, pop() { return 1; }, peek() { return 1; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => new Stack(fullStack).push(1), RangeError);
  assert.equal(stackMutations, 0);
  let queueMutations = 0;
  const fullQueue: QueueStorage<number> = {
    get length() { return Number.MAX_SAFE_INTEGER; },
    enqueue() { queueMutations += 1; }, dequeue() { return 1; }, peek() { return 1; }, clear() {}, snapshot() { return []; },
  };
  assert.throws(() => new Queue(fullQueue).enqueue(1), RangeError);
  assert.equal(queueMutations, 0);
});

test("seeded byte-operation replay agrees with array models", () => {
  let seed = 0x51a7;
  const next = (): number => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed >>> 24; };
  const stack = new Stack<number | undefined>(); const sm: (number | undefined)[] = [];
  const queue = new Queue<number | undefined>(); const qm: (number | undefined)[] = [];
  for (let i = 0; i < 4000; i += 1) {
    const byte = next(); const value = byte % 7 === 0 ? undefined : byte;
    if (byte % 4 === 0) { stack.push(value); sm.push(value); }
    else if (byte % 4 === 1) { queue.enqueue(value); qm.push(value); }
    else if (byte % 4 === 2) {
      if (sm.length) assert.equal(stack.pop(), sm.pop()); else assert.throws(() => stack.pop(), RangeError);
    } else {
      if (qm.length) assert.equal(queue.dequeue(), qm.shift()); else assert.throws(() => queue.dequeue(), RangeError);
    }
    assert.deepEqual([...stack], sm.slice().reverse()); assert.deepEqual([...queue], qm);
  }
});
