const MAX_NATIVE_ARRAY_CAPACITY = 0xffff_ffff;

export interface RingBufferDequeOptions {
  /** Number of slots to reserve initially. Defaults to 0. */
  initialCapacity?: number;
  /** Largest capacity this instance may allocate. Defaults to the JS Array limit. */
  maxCapacity?: number;
}

/**
 * A generic growable deque stored in a circular array.
 * Iterators are shallow snapshots acquired when `[Symbol.iterator]()` is called.
 */
export class RingBufferDeque<T> implements Iterable<T> {
  #storage: Array<T | undefined>;
  #head = 0;
  #lengthValue = 0;
  #capacityLimit: number;

  constructor(options: RingBufferDequeOptions = {}) {
    const initialCapacity = options.initialCapacity ?? 0;
    const maxCapacity = options.maxCapacity ?? MAX_NATIVE_ARRAY_CAPACITY;
    this.validateCapacity("initialCapacity", initialCapacity);
    this.validateCapacity("maxCapacity", maxCapacity);
    if (initialCapacity > MAX_NATIVE_ARRAY_CAPACITY) {
      throw new RangeError(`initialCapacity must be at most ${MAX_NATIVE_ARRAY_CAPACITY}`);
    }
    if (maxCapacity > MAX_NATIVE_ARRAY_CAPACITY) {
      throw new RangeError(`maxCapacity must be at most ${MAX_NATIVE_ARRAY_CAPACITY}`);
    }
    if (initialCapacity > maxCapacity) {
      throw new RangeError("initialCapacity cannot exceed maxCapacity");
    }
    this.#capacityLimit = maxCapacity;
    this.#storage = new Array<T | undefined>(initialCapacity);
  }

  /** Current number of stored values. */
  get length(): number {
    return this.#lengthValue;
  }

  /** Current number of allocated slots. */
  get capacity(): number {
    return this.#storage.length;
  }

  len(): number {
    return this.#lengthValue;
  }

  isEmpty(): boolean {
    return this.#lengthValue === 0;
  }

  pushFront(value: T): void {
    const nextLength = this.#lengthValue + 1;
    this.ensureCapacity(nextLength);
    const capacity = this.#storage.length;
    this.#head = (this.#head + capacity - 1) % capacity;
    this.#storage[this.#head] = value;
    this.#lengthValue = nextLength;
  }

  pushBack(value: T): void {
    const nextLength = this.#lengthValue + 1;
    this.ensureCapacity(nextLength);
    const index = (this.#head + this.#lengthValue) % this.#storage.length;
    this.#storage[index] = value;
    this.#lengthValue = nextLength;
  }

  popFront(): T {
    if (this.#lengthValue === 0) {
      throw new RangeError("cannot popFront from an empty deque");
    }
    const value = this.#storage[this.#head] as T;
    delete this.#storage[this.#head];
    this.#lengthValue--;
    if (this.#lengthValue === 0) this.#head = 0;
    else this.#head = (this.#head + 1) % this.#storage.length;
    return value;
  }

  popBack(): T {
    if (this.#lengthValue === 0) {
      throw new RangeError("cannot popBack from an empty deque");
    }
    const index = (this.#head + this.#lengthValue - 1) % this.#storage.length;
    const value = this.#storage[index] as T;
    delete this.#storage[index];
    this.#lengthValue--;
    if (this.#lengthValue === 0) this.#head = 0;
    return value;
  }

  peekFront(): T {
    if (this.#lengthValue === 0) {
      throw new RangeError("cannot peekFront on an empty deque");
    }
    return this.#storage[this.#head] as T;
  }

  peekBack(): T {
    if (this.#lengthValue === 0) {
      throw new RangeError("cannot peekBack on an empty deque");
    }
    const index = (this.#head + this.#lengthValue - 1) % this.#storage.length;
    return this.#storage[index] as T;
  }

  /** Remove all values and retain the allocated capacity. */
  clear(): void {
    for (let offset = 0; offset < this.#lengthValue; offset++) {
      delete this.#storage[(this.#head + offset) % this.#storage.length];
    }
    this.#head = 0;
    this.#lengthValue = 0;
  }

  toArray(): T[] {
    const values = new Array<T>(this.#lengthValue);
    for (let offset = 0; offset < this.#lengthValue; offset++) {
      values[offset] = this.#storage[(this.#head + offset) % this.#storage.length] as T;
    }
    return values;
  }

  [Symbol.iterator](): Iterator<T> {
    return this.toArray()[Symbol.iterator]();
  }

  private ensureCapacity(required: number): void {
    if (required <= this.#storage.length) return;
    if (required > this.#capacityLimit) {
      throw new RangeError(`capacity limit ${this.#capacityLimit} exceeded`);
    }

    const current = this.#storage.length;
    const doubled = current === 0 ? 1 : current * 2;
    const next = Math.min(this.#capacityLimit, Math.max(required, doubled));
    if (!Number.isSafeInteger(next) || next < required || next > MAX_NATIVE_ARRAY_CAPACITY) {
      throw new RangeError("ring buffer capacity cannot grow further");
    }

    const replacement = new Array<T | undefined>(next);
    for (let offset = 0; offset < this.#lengthValue; offset++) {
      replacement[offset] = this.#storage[(this.#head + offset) % current];
    }
    this.#storage = replacement;
    this.#head = 0;
  }

  private validateCapacity(name: string, value: number): void {
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new RangeError(`${name} must be a non-negative safe integer`);
    }
  }
}
