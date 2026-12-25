/**
 * The pushdown automaton's stack, as a linked list that is never changed.
 *
 * === Why not an array? ===
 *
 * The PDA records the stack after every step. With an array, each record is a
 * full copy, so n pushes keep 1 + 2 + ... + n symbols: memory grows with the
 * *square* of the run.
 *
 * Here a stack is its top node, and each node points at the stack below it.
 * Pushing makes one new node; popping just follows the pointer. Old stacks
 * stay valid and share everything they have in common:
 *
 *     after step 1:   A ──> $
 *     after step 2:   B ──> A ──> $        (A and $ are the same nodes)
 *     after step 3:         A ──> $        (popped: nothing new at all)
 *
 * So remembering "the stack after this step" costs one pointer, and the array
 * a caller wants to see is built only when they ask for it.
 *
 * The empty stack is `null`.
 *
 * @module stack
 */

/** One symbol on a stack, with everything below it. */
export interface StackNode {
  readonly symbol: string;
  readonly below: Stack;
  /** How many symbols this stack holds. */
  readonly height: number;
}

/** A stack: its top node, or null when empty. */
export type Stack = StackNode | null;

/** The stack with `symbol` on top of `below`. */
export function push(below: Stack, symbol: string): StackNode {
  return Object.freeze({
    symbol,
    below,
    height: below === null ? 1 : below.height + 1,
  });
}

/** The symbols of a stack, bottom first. */
export function toArray(top: Stack): string[] {
  const symbols = new Array<string>(top === null ? 0 : top.height);
  for (let node = top; node !== null; node = node.below) {
    symbols[node.height - 1] = node.symbol;
  }
  return symbols;
}
