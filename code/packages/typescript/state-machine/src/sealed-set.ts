/**
 * A set that can be read but not changed.
 *
 * A machine's definition is checked once, when it is built. If a getter hands
 * out the set the machine works from, any caller can add a state afterwards
 * and the checks mean nothing.
 *
 * TypeScript's `ReadonlySet` only hides `add` from the type checker, and
 * `Object.freeze` does not stop `Set.prototype.add`. So a getter returns a
 * *copy* that is also a `SealedSet`:
 *
 *     the machine's own set  --copy-->  SealedSet  ----> caller
 *                                       add / delete / clear throw
 *
 * It is still a real `Set`, so `has`, `size`, iteration, spreading and
 * `new Set(view)` (to get a changeable copy) all work. A caller who goes out
 * of their way with `Set.prototype.add.call` changes only the copy.
 *
 * @module sealed-set
 */

/** A `Set` of names whose mutating methods throw. */
export class SealedSet extends Set<string> {
  constructor(items: Iterable<string>) {
    // `new Set(items)` would call our throwing `add`, so fill it by hand.
    super();
    for (const item of items) {
      super.add(item);
    }
    Object.freeze(this);
  }

  override add(_item: string): never {
    throw new TypeError("This set is read-only");
  }

  override delete(_item: string): never {
    throw new TypeError("This set is read-only");
  }

  override clear(): never {
    throw new TypeError("This set is read-only");
  }
}
