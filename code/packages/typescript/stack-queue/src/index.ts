/** Minimal LIFO storage contract accepted by {@link Stack}. */
export interface StackStorage<T> {
  readonly length: number;
  push(value: T): void;
  pop(): T | undefined;
  peek(): T | undefined;
  clear(): void;
  /** Return a detached array ordered from top to bottom. */
  snapshot(): T[];
}

/** Minimal FIFO storage contract accepted by {@link Queue}. */
export interface QueueStorage<T> {
  readonly length: number;
  enqueue(value: T): void;
  dequeue(): T | undefined;
  peek(): T | undefined;
  clear(): void;
  /** Return a detached array ordered from front to back. */
  snapshot(): T[];
}

function checkedLength(length: number): number {
  if (!Number.isSafeInteger(length) || length < 0) {
    throw new TypeError("storage length must be a non-negative safe integer");
  }
  return length;
}

class ArrayStackStorage<T> implements StackStorage<T> {
  private values: T[] = [];
  get length(): number { return this.values.length; }
  push(value: T): void { this.values.push(value); }
  pop(): T | undefined { return this.values.pop(); }
  peek(): T | undefined { return this.values[this.values.length - 1]; }
  clear(): void { this.values.length = 0; }
  snapshot(): T[] { return this.values.slice().reverse(); }
}

class RingQueueStorage<T> implements QueueStorage<T> {
  private values: (T | undefined)[] = new Array(8);
  private head = 0;
  private count = 0;
  get length(): number { return this.count; }

  enqueue(value: T): void {
    if (this.count === this.values.length) this.grow();
    this.values[(this.head + this.count) % this.values.length] = value;
    this.count += 1;
  }

  dequeue(): T | undefined {
    if (this.count === 0) return undefined;
    const value = this.values[this.head];
    this.values[this.head] = undefined;
    this.head = (this.head + 1) % this.values.length;
    this.count -= 1;
    if (this.count === 0) this.head = 0;
    return value;
  }

  peek(): T | undefined { return this.count === 0 ? undefined : this.values[this.head]; }

  clear(): void {
    this.values.fill(undefined);
    this.head = 0;
    this.count = 0;
  }

  snapshot(): T[] {
    const result: T[] = [];
    for (let i = 0; i < this.count; i += 1) result.push(this.values[(this.head + i) % this.values.length] as T);
    return result;
  }

  private grow(): void {
    if (this.values.length > Math.floor(Number.MAX_SAFE_INTEGER / 2)) {
      throw new RangeError("queue capacity limit reached");
    }
    const next: (T | undefined)[] = new Array(this.values.length * 2);
    for (let i = 0; i < this.count; i += 1) next[i] = this.values[(this.head + i) % this.values.length];
    this.values = next;
    this.head = 0;
  }
}

/** Generic last-in, first-out container. Iteration snapshots top to bottom. */
export class Stack<T> implements Iterable<T> {
  readonly #storage: StackStorage<T>;

  constructor(storage?: StackStorage<T>) {
    this.#storage = storage ?? new ArrayStackStorage<T>();
    checkedLength(this.#storage.length);
  }

  push(value: T): void {
    const before = this.len();
    if (before === Number.MAX_SAFE_INTEGER) throw new RangeError("stack length limit reached");
    this.#storage.push(value);
    this.expectLength(before + 1);
  }

  pop(): T {
    this.requireNonEmpty("pop");
    const before = this.len();
    const value = this.#storage.pop();
    this.expectLength(before - 1);
    return value as T;
  }

  peek(): T {
    this.requireNonEmpty("peek");
    return this.#storage.peek() as T;
  }

  len(): number { return checkedLength(this.#storage.length); }
  isEmpty(): boolean { return this.len() === 0; }

  clear(): void {
    this.#storage.clear();
    this.expectLength(0);
  }

  [Symbol.iterator](): IterableIterator<T> {
    const count = this.len();
    const values = this.#storage.snapshot();
    if (!Array.isArray(values) || values.length !== count) throw new TypeError("stack storage snapshot length does not match storage length");
    return values.slice()[Symbol.iterator]();
  }

  private requireNonEmpty(operation: string): void {
    if (this.len() === 0) throw new RangeError(`cannot ${operation} an empty stack`);
  }

  private expectLength(expected: number): void {
    if (checkedLength(this.#storage.length) !== expected) throw new TypeError("stack storage violated its length contract");
  }
}

/** Generic first-in, first-out container. Iteration snapshots front to back. */
export class Queue<T> implements Iterable<T> {
  readonly #storage: QueueStorage<T>;

  constructor(storage?: QueueStorage<T>) {
    this.#storage = storage ?? new RingQueueStorage<T>();
    checkedLength(this.#storage.length);
  }

  enqueue(value: T): void {
    const before = this.len();
    if (before === Number.MAX_SAFE_INTEGER) throw new RangeError("queue length limit reached");
    this.#storage.enqueue(value);
    this.expectLength(before + 1);
  }

  dequeue(): T {
    this.requireNonEmpty("dequeue");
    const before = this.len();
    const value = this.#storage.dequeue();
    this.expectLength(before - 1);
    return value as T;
  }

  peek(): T {
    this.requireNonEmpty("peek");
    return this.#storage.peek() as T;
  }

  len(): number { return checkedLength(this.#storage.length); }
  isEmpty(): boolean { return this.len() === 0; }

  clear(): void {
    this.#storage.clear();
    this.expectLength(0);
  }

  [Symbol.iterator](): IterableIterator<T> {
    const count = this.len();
    const values = this.#storage.snapshot();
    if (!Array.isArray(values) || values.length !== count) throw new TypeError("queue storage snapshot length does not match storage length");
    return values.slice()[Symbol.iterator]();
  }

  private requireNonEmpty(operation: string): void {
    if (this.len() === 0) throw new RangeError(`cannot ${operation} an empty queue`);
  }

  private expectLength(expected: number): void {
    if (checkedLength(this.#storage.length) !== expected) throw new TypeError("queue storage violated its length contract");
  }
}
