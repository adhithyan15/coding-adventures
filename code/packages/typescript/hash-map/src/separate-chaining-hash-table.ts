export type HashFunction<K> = (key: K) => number;
export type KeyEquality<K> = (left: K, right: K) => boolean;

interface Entry<K, V> {
  readonly key: K;
  value: V;
  readonly hash: number;
}

const DEFAULT_CAPACITY = 8;
const MAX_CAPACITY = 1 << 20;
const MAX_LOAD_FACTOR = 0.75;

/**
 * A mutable hash table using separate chaining.
 *
 * The supplied hash and equality functions must remain stable for resident
 * keys, and equality must imply identical uint32 hashes.
 */
export class SeparateChainingHashTable<K, V> implements Iterable<[K, V]> {
  #buckets: Array<Entry<K, V>[]>;
  #insertionOrder: Entry<K, V>[] = [];
  #hashKey: HashFunction<K>;
  #keysEqual: KeyEquality<K>;
  #count = 0;
  #adapterCallbackActive = false;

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
    this.#buckets = Array.from({ length: capacity }, () => []);
  }

  get size(): number {
    this.#assertNotInAdapterCallback();
    return this.#count;
  }

  get capacity(): number {
    this.#assertNotInAdapterCallback();
    return this.#buckets.length;
  }

  has(key: K): boolean {
    this.#assertNotInAdapterCallback();
    const hash = this.#checkedHash(key);
    return this.#findEntry(key, hash) !== undefined;
  }

  get(key: K): V | undefined {
    this.#assertNotInAdapterCallback();
    const hash = this.#checkedHash(key);
    return this.#findEntry(key, hash)?.value;
  }

  set(key: K, value: V): this {
    this.#assertNotInAdapterCallback();
    const hash = this.#checkedHash(key);
    const existing = this.#findEntry(key, hash);
    if (existing !== undefined) {
      existing.value = value;
      return this;
    }

    this.#ensureCapacityForOneMore();
    const entry: Entry<K, V> = { key, value, hash };
    this.#buckets[this.#bucketIndex(hash)].push(entry);
    this.#insertionOrder.push(entry);
    this.#count += 1;
    return this;
  }

  delete(key: K): boolean {
    this.#assertNotInAdapterCallback();
    const hash = this.#checkedHash(key);
    const bucket = this.#buckets[this.#bucketIndex(hash)];
    const bucketIndex = bucket.findIndex(
      (entry) => entry.hash === hash && this.#equalsKeys(entry.key, key),
    );
    if (bucketIndex < 0) return false;

    const [entry] = bucket.splice(bucketIndex, 1);
    const orderIndex = this.#insertionOrder.indexOf(entry);
    this.#insertionOrder.splice(orderIndex, 1);
    this.#count -= 1;
    return true;
  }

  clear(): this {
    this.#assertNotInAdapterCallback();
    this.#buckets = Array.from({ length: this.capacity }, () => []);
    this.#insertionOrder.length = 0;
    this.#count = 0;
    return this;
  }

  keys(): K[] {
    this.#assertNotInAdapterCallback();
    return this.#insertionOrder.map(({ key }) => key);
  }

  values(): V[] {
    this.#assertNotInAdapterCallback();
    return this.#insertionOrder.map(({ value }) => value);
  }

  entries(): Array<[K, V]> {
    this.#assertNotInAdapterCallback();
    return this.#insertionOrder.map(({ key, value }) => [key, value]);
  }

  keysIterator(): IterableIterator<K> {
    this.#assertNotInAdapterCallback();
    return this.keys()[Symbol.iterator]();
  }

  valuesIterator(): IterableIterator<V> {
    this.#assertNotInAdapterCallback();
    return this.values()[Symbol.iterator]();
  }

  entriesIterator(): IterableIterator<[K, V]> {
    this.#assertNotInAdapterCallback();
    return this.entries()[Symbol.iterator]();
  }

  [Symbol.iterator](): IterableIterator<[K, V]> {
    this.#assertNotInAdapterCallback();
    return this.entriesIterator();
  }

  #checkedHash(key: K): number {
    const hash = this.#callAdapter(() => this.#hashKey(key));
    if (!Number.isInteger(hash) || hash < 0 || hash > 0xffff_ffff) {
      throw new RangeError("hash must return a uint32 integer");
    }
    return hash;
  }

  #equalsKeys(left: K, right: K): boolean {
    const result: unknown = this.#callAdapter(() => this.#keysEqual(left, right));
    if (typeof result !== "boolean") {
      throw new TypeError("equals must return a boolean");
    }
    return result;
  }

  #assertNotInAdapterCallback(): void {
    if (this.#adapterCallbackActive) {
      throw new Error("hash and equality callbacks must not re-enter the table");
    }
  }

  #callAdapter<T>(callback: () => T): T {
    this.#assertNotInAdapterCallback();
    this.#adapterCallbackActive = true;
    try {
      return callback();
    } finally {
      this.#adapterCallbackActive = false;
    }
  }

  #bucketIndex(hash: number): number {
    return hash % this.#buckets.length;
  }

  #findEntry(key: K, hash: number): Entry<K, V> | undefined {
    return this.#buckets[this.#bucketIndex(hash)].find(
      (entry) => entry.hash === hash && this.#equalsKeys(entry.key, key),
    );
  }

  #ensureCapacityForOneMore(): void {
    if ((this.#count + 1) / this.capacity <= MAX_LOAD_FACTOR) return;

    let nextCapacity = this.capacity;
    while ((this.#count + 1) / nextCapacity > MAX_LOAD_FACTOR) {
      if (nextCapacity === MAX_CAPACITY) {
        throw new RangeError("hash table capacity limit exceeded");
      }
      nextCapacity = Math.min(nextCapacity * 2, MAX_CAPACITY);
    }

    const nextBuckets: Array<Entry<K, V>[]> = Array.from(
      { length: nextCapacity },
      () => [],
    );
    for (const entry of this.#insertionOrder) {
      nextBuckets[entry.hash % nextCapacity].push(entry);
    }
    this.#buckets = nextBuckets;
  }
}
