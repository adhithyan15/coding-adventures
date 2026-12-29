const MAX_NATIVE_ARRAY_CAPACITY = 0xffff_ffff;

export interface DynamicArrayOptions {
  /** Number of element slots to reserve initially. Defaults to 0. */
  initialCapacity?: number;
  /** Largest capacity this instance may allocate. Defaults to the JS Array limit. */
  maxCapacity?: number;
}

/**
 * A mutable, contiguous, growable array with checked indexes and capacity.
 * Iterators are snapshots taken when `[Symbol.iterator]()` is called.
 */
export class DynamicArray<T> implements Iterable<T> {
  #storage: T[];
  #lengthValue = 0;
  #capacityLimit: number;

  constructor(options: DynamicArrayOptions = {}) {
    const initialCapacity = options.initialCapacity ?? 0;
    const maxCapacity = options.maxCapacity ?? MAX_NATIVE_ARRAY_CAPACITY;
    this.validateCapacity("initialCapacity", initialCapacity);
    this.validateCapacity("maxCapacity", maxCapacity);
    if (maxCapacity > MAX_NATIVE_ARRAY_CAPACITY) {
      throw new RangeError(`maxCapacity must be at most ${MAX_NATIVE_ARRAY_CAPACITY}`);
    }
    if (initialCapacity > maxCapacity) {
      throw new RangeError("initialCapacity cannot exceed maxCapacity");
    }
    this.#capacityLimit = maxCapacity;
    this.#storage = new Array<T>(initialCapacity);
  }

  /** Current number of elements. */
  get length(): number {
    return this.#lengthValue;
  }

  /** Current number of reserved slots. */
  get capacity(): number {
    return this.#storage.length;
  }

  len(): number {
    return this.#lengthValue;
  }

  get(index: number): T {
    this.assertElementIndex(index);
    return this.#storage[index];
  }

  set(index: number, value: T): void {
    this.assertElementIndex(index);
    this.#storage[index] = value;
  }

  append(value: T): void {
    const nextLength = this.#lengthValue + 1;
    this.ensureCapacity(nextLength);
    this.#storage[this.#lengthValue] = value;
    this.#lengthValue = nextLength;
  }

  /** Remove and return the final element. Throws RangeError when empty. */
  pop(): T {
    if (this.#lengthValue === 0) {
      throw new RangeError("cannot pop from an empty DynamicArray");
    }
    const lastIndex = this.#lengthValue - 1;
    const value = this.#storage[lastIndex];
    delete this.#storage[lastIndex];
    this.#lengthValue = lastIndex;
    return value;
  }

  /** Insert before index; index equal to length appends. */
  insert(index: number, value: T): void {
    this.assertInsertIndex(index);
    const nextLength = this.#lengthValue + 1;
    this.ensureCapacity(nextLength);
    for (let cursor = this.#lengthValue; cursor > index; cursor--) {
      this.#storage[cursor] = this.#storage[cursor - 1];
    }
    this.#storage[index] = value;
    this.#lengthValue = nextLength;
  }

  /** Remove and return the element at index. */
  remove(index: number): T {
    this.assertElementIndex(index);
    const removed = this.#storage[index];
    for (let cursor = index; cursor < this.#lengthValue - 1; cursor++) {
      this.#storage[cursor] = this.#storage[cursor + 1];
    }
    delete this.#storage[this.#lengthValue - 1];
    this.#lengthValue--;
    return removed;
  }

  /** Remove all elements while retaining the current capacity. */
  clear(): void {
    for (let index = 0; index < this.#lengthValue; index++) {
      delete this.#storage[index];
    }
    this.#lengthValue = 0;
  }

  toArray(): T[] {
    return this.#storage.slice(0, this.#lengthValue);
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
      throw new RangeError("DynamicArray capacity cannot grow further");
    }
    this.#storage.length = next;
  }

  private assertElementIndex(index: number): void {
    if (!Number.isInteger(index) || index < 0 || index >= this.#lengthValue) {
      throw new RangeError(`index ${index} is outside [0, ${this.#lengthValue})`);
    }
  }

  private assertInsertIndex(index: number): void {
    if (!Number.isInteger(index) || index < 0 || index > this.#lengthValue) {
      throw new RangeError(`index ${index} is outside [0, ${this.#lengthValue}]`);
    }
  }

  private validateCapacity(name: string, value: number): void {
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new RangeError(`${name} must be a non-negative safe integer`);
    }
  }
}
