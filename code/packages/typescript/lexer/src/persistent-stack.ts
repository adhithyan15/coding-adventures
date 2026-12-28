/**
 * Persistent stack — a stack whose copies share structure (F12)
 * ==============================================================
 *
 * F12's one-token-at-a-time lexing lets a parser take a `LexerSnapshot`
 * before *every* token, and a snapshot has to remember the group (mode)
 * stack. If the stack were an array, every snapshot would copy it, so `t`
 * snapshots taken at nesting depth `d` would cost `t × d` memory: a few
 * kilobytes of deeply nested input, with a snapshot per token, can grow to
 * hundreds of megabytes.
 *
 * A *persistent* stack never changes a node once it has been built. Pushing
 * makes a new node that points at the old top; popping just hands back the
 * node underneath. Nothing is ever copied, so "copying" a stack is copying
 * one reference:
 *
 * ```text
 *   s1 = [a, b]          s1 ──▶ b ──▶ a
 *   s2 = s1              s2 ──┘                 (O(1): the same node)
 *   s3 = s2.push(c)      s3 ──▶ c ──▶ b ──▶ a   (c's `below` IS s1's node)
 *   s4 = s1.pop()        s4 ──────────▶ a       (s1, s2, s3 unchanged)
 * ```
 *
 * Think of a family tree read upward: every stack is "a node and its
 * ancestors". Two stacks that share an ancestor share every node from that
 * ancestor down, the way two cousins share their grandparents.
 *
 * Every operation the lexer needs is O(1):
 *
 * | operation          | method          | cost                          |
 * |--------------------|-----------------|-------------------------------|
 * | active group       | `top`           | read a field                  |
 * | depth              | `length`        | read a field (cached per node)|
 * | push               | `push(v)`       | one new node                  |
 * | pop, floor at 1    | `pop()`         | read a field                  |
 * | set-mode (replace) | `withTop(v)`    | one new node (none if equal)  |
 * | snapshot           | (the reference) | nothing                       |
 *
 * The stack is never empty: it is built with one value (`of`) and `pop()`
 * stops at the bottom entry, which is the lexer's floor (the start mode can
 * never be popped). Nodes are frozen, so a snapshot that shares a node can
 * trust it never changes. JavaScript's garbage collector frees a node once
 * no stack can reach it, and frees long chains without recursion, so unlike
 * a reference-counted port (Rust) no hand-written iterative drop is needed.
 */
export class PersistentStack<T> {
  /** The value on top of the stack: for the lexer, the active group. */
  readonly top: T;

  /** The stack under the top value, or `null` for the bottom entry. */
  readonly below: PersistentStack<T> | null;

  /** How many values the stack holds (always at least 1). */
  readonly length: number;

  private constructor(top: T, below: PersistentStack<T> | null) {
    this.top = top;
    this.below = below;
    this.length = below === null ? 1 : below.length + 1;
    Object.freeze(this);
  }

  /** A stack holding just `value`. */
  static of<T>(value: T): PersistentStack<T> {
    return new PersistentStack(value, null);
  }

  /** A new stack with `value` on top of this one. This stack is unchanged. */
  push(value: T): PersistentStack<T> {
    return new PersistentStack(value, this);
  }

  /**
   * The stack without its top value. The bottom entry is the floor: a
   * one-entry stack pops to itself, so the result is never empty.
   */
  pop(): PersistentStack<T> {
    return this.below ?? this;
  }

  /**
   * The stack with its top value replaced (the lexer's `set-mode`). If the
   * top already is `value`, this very stack comes back, so a transition that
   * changes nothing allocates nothing and keeps sharing.
   */
  withTop(value: T): PersistentStack<T> {
    if (Object.is(this.top, value)) return this;
    return new PersistentStack(value, this.below);
  }

  /** The values bottom first, as a new array. O(length): not for hot paths. */
  toArray(): T[] {
    const out = new Array<T>(this.length);
    let node: PersistentStack<T> | null = this;
    for (let i = this.length - 1; node !== null; i--) {
      out[i] = node.top;
      node = node.below;
    }
    return out;
  }
}
