/**
 * A set nobody can change.
 *
 * The analyzer decides what counts as a filesystem read, a network module or a
 * process spawn by asking a handful of sets. Whoever can edit one of those sets
 * can make a capability invisible, so their owner must seal them (CLAUDE.md
 * rule 20).
 *
 * `Object.freeze` is not enough for a `Set`: freezing locks an object's
 * *properties*, but a set's members live in an internal slot that `add`,
 * `delete` and `clear` still write to. Subclassing `Set` and overriding those
 * three does not work either, because `Set.prototype.add.call(subclass, x)`
 * skips the override and writes the slot directly.
 *
 * So `FrozenSet` is not a `Set` at all. It holds one in a private field and
 * forwards only the reading operations:
 *
 *     caller ──has/size/iterate──▶ FrozenSet ──▶ #items (unreachable)
 *     caller ──add/delete/clear──▶ FrozenSet ──▶ TypeError
 *     Set.prototype.add.call(…)  ─────────────▶ TypeError (not a Set)
 *
 * The instance, the class and its prototype are frozen too, so `has` cannot be
 * replaced on any of them.
 */
export class FrozenSet<T> implements ReadonlySet<T> {
  readonly #items: Set<T>;

  constructor(items: Iterable<T>) {
    this.#items = new Set(items);
    Object.freeze(this);
  }

  get size(): number {
    return this.#items.size;
  }

  has(value: T): boolean {
    return this.#items.has(value);
  }

  /** The callback receives this wrapper, never the set inside it. */
  forEach(callbackfn: (value: T, value2: T, set: ReadonlySet<T>) => void, thisArg?: unknown): void {
    this.#items.forEach((value) => callbackfn.call(thisArg, value, value, this));
  }

  entries() {
    return this.#items.entries();
  }

  keys() {
    return this.#items.keys();
  }

  values() {
    return this.#items.values();
  }

  [Symbol.iterator]() {
    return this.#items.values();
  }

  // The mutators exist only to fail loudly. A plain-JavaScript caller, or one
  // that cast the type away, gets an error instead of a silent no-op.

  add(_value: T): never {
    throw new TypeError("this set is frozen: add is not allowed");
  }

  delete(_value: T): never {
    throw new TypeError("this set is frozen: delete is not allowed");
  }

  clear(): never {
    throw new TypeError("this set is frozen: clear is not allowed");
  }
}

Object.freeze(FrozenSet.prototype);
Object.freeze(FrozenSet);
