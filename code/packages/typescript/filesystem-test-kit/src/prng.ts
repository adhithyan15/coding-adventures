/**
 * Deterministic dependency-free `xorshift32` PRNG used by shattering schedules,
 * property-based state-machine generators, and hostile path/payload mutators.
 */

export class Xorshift32 {
  private state: number;

  public constructor(seed: number) {
    const normalized = seed >>> 0;
    this.state = normalized === 0 ? 0x6d2b79f5 : normalized;
  }

  /** Advance state and return an unsigned 32-bit integer. */
  public nextU32(): number {
    let x = this.state;
    x ^= (x << 13) >>> 0;
    x ^= x >>> 17;
    x ^= (x << 5) >>> 0;
    this.state = x >>> 0;
    return this.state;
  }

  /** Uniformly sample an integer in `0 <= k < bound` (`bound >= 1`). */
  public nextBelow(bound: number): number {
    return this.nextU32() % bound;
  }

  /** Return a fresh Fisher-Yates shuffled copy of `items`. */
  public shuffle<T>(items: readonly T[]): T[] {
    const copy = [...items];
    for (let i = copy.length - 1; i > 0; i -= 1) {
      const j = this.nextBelow(i + 1);
      const tmp = copy[i];
      copy[i] = copy[j];
      copy[j] = tmp;
    }
    return copy;
  }
}
