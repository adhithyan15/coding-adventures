/**
 * A failed lookup in a DisjointSet initialized from a finite iterable.
 * Keeping the original value lets callers handle arbitrary keys without
 * parsing an error message or depending on their string representation.
 */
export class UnknownElementError extends Error {
  readonly element: unknown;

  constructor(element: unknown) {
    super("Disjoint-set element is not in the initialized set");
    this.name = "UnknownElementError";
    this.element = element;
  }
}

/** Compare values with the same equivalence rule used by JavaScript Map keys. */
function sameValueZero<T>(left: T, right: T): boolean {
  return (
    left === right ||
    (typeof left === "number" &&
      typeof right === "number" &&
      Number.isNaN(left) &&
      Number.isNaN(right))
  );
}

/**
 * A mutable partition of a fixed collection of values.
 *
 * Think of each initialized value as an island. `union` builds a bridge
 * between two islands; `find` follows parent links until it reaches the
 * signpost shared by the island group. Roots are implementation details and
 * can change when groups join.
 *
 * Path compression shortens each trail after a lookup. Union by size attaches
 * the smaller tree under the larger one. Together these techniques give an
 * amortized O(α(n)) time per operation, where α is inverse Ackermann; building
 * the structure is O(n) time and space. One find can traverse O(log n) links
 * before compression because union by size at least doubles the smaller tree
 * whenever a node's depth increases.
 *
 * Membership uses Map's SameValueZero equality: NaN equals itself, +0 and -0
 * are one key, and objects use identity. The class is mutable and synchronous;
 * it does not promise thread safety, persistence, rollback, iteration, or
 * stable representatives.
 */
export class DisjointSet<T> {
  private readonly _parent = new Map<T, T>();
  private readonly _size = new Map<T, number>();
  private _componentCount = 0;

  /** Consume the iterable once, making one singleton component per key. */
  constructor(elements: Iterable<T>) {
    for (const element of elements) {
      if (this._parent.has(element)) continue;
      this._parent.set(element, element);
      this._size.set(element, 1);
      this._componentCount += 1;
    }
  }

  /** Return the current representative, compressing the parent path. */
  find(element: T): T {
    this._assertKnown(element);
    const parent = this._parent.get(element)!;

    // Strict inequality would mistake NaN's self-parent link for a tree edge.
    // `has` above matters too: undefined is a valid key and parent value.
    if (!sameValueZero(parent, element)) {
      this._parent.set(element, this.find(parent));
    }
    return this._parent.get(element)!;
  }

  /** Join two components, returning true only when a merge took place. */
  union(left: T, right: T): boolean {
    // Validate both arguments before compressing either path. An invalid right
    // argument therefore cannot partially apply a requested union.
    this._assertKnown(left);
    this._assertKnown(right);
    let leftRoot = this.find(left);
    let rightRoot = this.find(right);
    if (sameValueZero(leftRoot, rightRoot)) return false;

    let leftSize = this._size.get(leftRoot)!;
    let rightSize = this._size.get(rightRoot)!;
    if (leftSize < rightSize) {
      [leftRoot, rightRoot] = [rightRoot, leftRoot];
      [leftSize, rightSize] = [rightSize, leftSize];
    }

    this._parent.set(rightRoot, leftRoot);
    this._size.set(leftRoot, leftSize + rightSize);
    this._size.delete(rightRoot);
    this._componentCount -= 1;
    return true;
  }

  /** Report whether two initialized values share a component. */
  connected(left: T, right: T): boolean {
    return sameValueZero(this.find(left), this.find(right));
  }

  /** Snapshot one component in first-initialized member order. */
  membersOf(element: T): readonly T[] {
    this._assertKnown(element);
    const root = this.find(element);
    const members: T[] = [];
    for (const member of this._parent.keys()) {
      if (sameValueZero(this.find(member), root)) members.push(member);
    }
    return Object.freeze(members);
  }

  /** Return the number of current components. */
  componentCount(): number {
    return this._componentCount;
  }

  /** Return the number of initialized values in this element's component. */
  sizeOf(element: T): number {
    return this._size.get(this.find(element))!;
  }

  /** Map.has separates an absent key from a present key named undefined. */
  private _assertKnown(element: T): void {
    if (!this._parent.has(element)) throw new UnknownElementError(element);
  }
}
