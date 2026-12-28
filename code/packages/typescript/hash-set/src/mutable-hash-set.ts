import {
  OpenAddressingHashTable,
  SeparateChainingHashTable,
  type HashFunction,
  type KeyEquality,
} from "@coding-adventures/hash-map";

/** A mutable set backed by DT18's linear-probing table. */
export class OpenAddressingHashSet<T> implements Iterable<T> {
  private readonly table: OpenAddressingHashTable<T, undefined>;

  constructor(hash: HashFunction<T>, equals: KeyEquality<T>, capacity?: number) {
    this.table = new OpenAddressingHashTable(hash, equals, capacity);
  }

  get size(): number {
    return this.table.size;
  }

  add(value: T): this {
    this.table.set(value, undefined);
    return this;
  }

  has(value: T): boolean {
    return this.table.has(value);
  }

  delete(value: T): boolean {
    return this.table.delete(value);
  }

  clear(): this {
    this.table.clear();
    return this;
  }

  toArray(): T[] {
    return this.table.keys();
  }

  [Symbol.iterator](): IterableIterator<T> {
    return this.toArray()[Symbol.iterator]();
  }
}

/** A mutable set backed by DT18's separate-chaining table. */
export class SeparateChainingHashSet<T> implements Iterable<T> {
  private readonly table: SeparateChainingHashTable<T, undefined>;

  constructor(hash: HashFunction<T>, equals: KeyEquality<T>, capacity?: number) {
    this.table = new SeparateChainingHashTable(hash, equals, capacity);
  }

  get size(): number {
    return this.table.size;
  }

  add(value: T): this {
    this.table.set(value, undefined);
    return this;
  }

  has(value: T): boolean {
    return this.table.has(value);
  }

  delete(value: T): boolean {
    return this.table.delete(value);
  }

  clear(): this {
    this.table.clear();
    return this;
  }

  toArray(): T[] {
    return this.table.keys();
  }

  [Symbol.iterator](): IterableIterator<T> {
    return this.toArray()[Symbol.iterator]();
  }
}
