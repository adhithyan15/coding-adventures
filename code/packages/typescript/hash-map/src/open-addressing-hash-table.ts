import type { HashFunction, KeyEquality } from "./separate-chaining-hash-table.js";

interface Entry<K, V> {
  readonly key: K;
  readonly hash: number;
  value: V;
}

type Slot<K, V> = Entry<K, V> | typeof TOMBSTONE | undefined;
const TOMBSTONE = Symbol("hash-table tombstone");
const DEFAULT_CAPACITY = 8;
const MAX_CAPACITY = 1 << 20;
const MAX_LOAD = 0.7;

/** Raised when a hash/equality callback calls back into its table. */
export class ReentrantHashTableOperationError extends Error {
  constructor() {
    super("table operations are not allowed from hash or equality callbacks");
    this.name = "ReentrantHashTableOperationError";
  }
}

/**
 * A mutable insertion-ordered hash table that resolves collisions by linear
 * probing. Callbacks must be deterministic and stable for resident keys, and
 * equality must imply equal uint32 hashes.
 */
export class OpenAddressingHashTable<K, V> implements Iterable<[K, V]> {
  #slots: Array<Slot<K, V>>;
  #insertionOrder: Entry<K, V>[] = [];
  #hashKey: HashFunction<K>;
  #keysEqual: KeyEquality<K>;
  #count = 0;
  #tombstoneCount = 0;
  #callbackActive = false;

  constructor(
    hash: HashFunction<K>,
    equals: KeyEquality<K>,
    capacity = DEFAULT_CAPACITY,
  ) {
    if (!Number.isSafeInteger(capacity) || capacity < 1 || capacity > MAX_CAPACITY) {
      throw new RangeError(`capacity must be an integer from 1 through ${MAX_CAPACITY}`);
    }
    this.#hashKey = hash;
    this.#keysEqual = equals;
    this.#slots = new Array<Slot<K, V>>(capacity);
  }

  get size(): number {
    this.#assertNotInCallback();
    return this.#count;
  }

  get capacity(): number {
    this.#assertNotInCallback();
    return this.#slots.length;
  }

  has(key: K): boolean {
    this.#assertNotInCallback();
    const hash = this.#checkedHash(key);
    return this.#findSlot(key, hash).entry !== undefined;
  }

  get(key: K): V | undefined {
    this.#assertNotInCallback();
    const hash = this.#checkedHash(key);
    return this.#findSlot(key, hash).entry?.value;
  }

  set(key: K, value: V): this {
    this.#assertNotInCallback();
    const hash = this.#checkedHash(key);
    const found = this.#findSlot(key, hash);
    if (found.entry !== undefined) {
      found.entry.value = value;
      return this;
    }

    const nextCapacity = this.#capacityForOneMore();
    const grew = nextCapacity !== this.capacity;
    if (grew) this.#rebuild(nextCapacity);
    const target = grew ? this.#emptyOrTombstoneSlot(hash) : found.index;
    if (this.#slots[target] === TOMBSTONE) this.#tombstoneCount -= 1;
    const entry: Entry<K, V> = { key, hash, value };
    this.#slots[target] = entry;
    this.#insertionOrder.push(entry);
    this.#count += 1;
    return this;
  }

  delete(key: K): boolean {
    this.#assertNotInCallback();
    const hash = this.#checkedHash(key);
    const found = this.#findSlot(key, hash);
    if (found.entry === undefined) return false;

    this.#slots[found.index] = TOMBSTONE;
    this.#insertionOrder.splice(this.#insertionOrder.indexOf(found.entry), 1);
    this.#count -= 1;
    this.#tombstoneCount += 1;
    if (
      this.#tombstoneCount >= Math.ceil(this.capacity / 4) &&
      this.#tombstoneCount > this.#count
    ) {
      this.#rebuild(this.capacity);
    }
    return true;
  }

  clear(): this {
    this.#assertNotInCallback();
    this.#slots = new Array<Slot<K, V>>(this.capacity);
    this.#insertionOrder.length = 0;
    this.#count = 0;
    this.#tombstoneCount = 0;
    return this;
  }

  keys(): K[] {
    this.#assertNotInCallback();
    return this.#insertionOrder.map(({ key }) => key);
  }

  values(): V[] {
    this.#assertNotInCallback();
    return this.#insertionOrder.map(({ value }) => value);
  }

  entries(): Array<[K, V]> {
    this.#assertNotInCallback();
    return this.#insertionOrder.map(({ key, value }) => [key, value]);
  }

  keysIterator(): IterableIterator<K> {
    this.#assertNotInCallback();
    return this.keys()[Symbol.iterator]();
  }

  valuesIterator(): IterableIterator<V> {
    this.#assertNotInCallback();
    return this.values()[Symbol.iterator]();
  }

  entriesIterator(): IterableIterator<[K, V]> {
    this.#assertNotInCallback();
    return this.entries()[Symbol.iterator]();
  }

  [Symbol.iterator](): IterableIterator<[K, V]> {
    this.#assertNotInCallback();
    return this.entriesIterator();
  }

  #checkedHash(key: K): number {
    const hash = this.#callCallback(() => this.#hashKey(key));
    if (!Number.isInteger(hash) || hash < 0 || hash > 0xffff_ffff) {
      throw new RangeError("hash must return a uint32 integer");
    }
    return hash;
  }

  #equalsKeys(left: K, right: K): boolean {
    const result: unknown = this.#callCallback(() => this.#keysEqual(left, right));
    if (typeof result !== "boolean") {
      throw new TypeError("equals must return a boolean");
    }
    return result;
  }

  #assertNotInCallback(): void {
    if (this.#callbackActive) throw new ReentrantHashTableOperationError();
  }

  #callCallback<T>(callback: () => T): T {
    this.#callbackActive = true;
    try {
      return callback();
    } finally {
      this.#callbackActive = false;
    }
  }

  /** Probe at most one full cycle, remembering a reusable tombstone. */
  #findSlot(key: K, hash: number): { index: number; entry?: Entry<K, V> } {
    const capacity = this.capacity;
    let index = hash % capacity;
    let firstTombstone = -1;
    for (let visited = 0; visited < capacity; visited += 1) {
      const slot = this.#slots[index];
      if (slot === undefined) {
        return { index: firstTombstone >= 0 ? firstTombstone : index };
      }
      if (slot === TOMBSTONE) {
        if (firstTombstone < 0) firstTombstone = index;
      } else if (slot.hash === hash && this.#equalsKeys(slot.key, key)) {
        return { index, entry: slot };
      }
      index = (index + 1) % capacity;
    }
    return { index: firstTombstone };
  }

  #emptyOrTombstoneSlot(hash: number): number {
    let index = hash % this.capacity;
    for (let visited = 0; visited < this.capacity; visited += 1) {
      if (this.#slots[index] === undefined || this.#slots[index] === TOMBSTONE) return index;
      index = (index + 1) % this.capacity;
    }
    throw new Error("hash table has no insertion slot");
  }

  #capacityForOneMore(): number {
    let nextCapacity = this.capacity;
    while ((this.#count + 1) / nextCapacity > MAX_LOAD) {
      if (nextCapacity === MAX_CAPACITY) {
        throw new RangeError("hash table capacity limit exceeded");
      }
      nextCapacity = Math.min(nextCapacity * 2, MAX_CAPACITY);
    }
    if (nextCapacity > MAX_CAPACITY) {
      throw new RangeError("hash table capacity limit exceeded");
    }
    return nextCapacity;
  }

  /** Build completely from cached hashes, then swap so iteration order survives. */
  #rebuild(capacity: number): void {
    const nextSlots = new Array<Slot<K, V>>(capacity);
    for (const entry of this.#insertionOrder) {
      let index = entry.hash % capacity;
      while (nextSlots[index] !== undefined) index = (index + 1) % capacity;
      nextSlots[index] = entry;
    }
    this.#slots = nextSlots;
    this.#tombstoneCount = 0;
  }
}
