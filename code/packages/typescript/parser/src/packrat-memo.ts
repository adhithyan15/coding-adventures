/**
 * packrat-memo.ts — the packrat cache, indexed by how far each result looked
 * ==========================================================================
 *
 * A packrat parser remembers, for each (rule, position), whether the rule
 * matched there and where it ended. F12 adds a twist: tokens can change.
 * When the parser re-reads token p in another lexer mode, every remembered
 * result that looked at token p or later was computed from tokens that no
 * longer exist, and must go.
 *
 * Each entry records `maxExamined`, the highest token index its
 * computation read (lookahead included). "Every entry that looked at p or
 * later" is then "every entry with maxExamined >= p". Scanning the whole
 * cache for those costs O(cache) per re-read, and the cache holds
 * O(rules x tokens) entries, so a file with one correction per statement
 * took quadratic time. Here entries are also filed in buckets by
 * maxExamined:
 *
 *     maxExamined:   0    1    2    3    4    5    6
 *     bucket:       {a}  {}   {b,c} {} {d}  {}   {e}     top = 6
 *
 *     takeFrom(4)  visits buckets 6, 5, 4 and takes e and d
 *
 * A parser moves forward and re-reads near where it is, so the buckets at
 * or past p are few and the cost is proportional to what is removed.
 * Indexing is switched off for parsers that never re-read, so they pay
 * nothing for it.
 */

/** What the index needs to know about an entry. */
export interface IndexedEntry {
  readonly maxExamined: number;
  /** Still being computed (left recursion): never taken. */
  readonly inProgress?: boolean;
}

export class PackratMemo<E extends IndexedEntry> {
  private readonly entries = new Map<string, E>();
  private readonly byExamined: Array<Set<string> | undefined> = [];
  private readonly indexed: boolean;
  /** Highest bucket index that may be non-empty. */
  private top = -1;

  /** @param indexed - Keep the by-maxExamined index (needed only to re-read). */
  constructor(indexed: boolean) {
    this.indexed = indexed;
  }

  get(key: string): E | undefined {
    return this.entries.get(key);
  }

  set(key: string, entry: E): void {
    if (this.indexed) {
      const old = this.entries.get(key);
      if (old !== undefined) this.byExamined[old.maxExamined]?.delete(key);
      let bucket = this.byExamined[entry.maxExamined];
      if (bucket === undefined) {
        bucket = new Set();
        this.byExamined[entry.maxExamined] = bucket;
      }
      bucket.add(key);
      if (entry.maxExamined > this.top) this.top = entry.maxExamined;
    }
    this.entries.set(key, entry);
  }

  /**
   * Remove and return the finished entries with `maxExamined >= index`.
   * Also reports the work done (buckets visited plus entries moved), which
   * the parser charges against its budget.
   */
  takeFrom(index: number): { taken: Array<[string, E]>; work: number } {
    const taken: Array<[string, E]> = [];
    let work = 0;
    for (let i = this.top; i >= index && i >= 0; i--) {
      work += 1;
      const bucket = this.byExamined[i];
      if (bucket === undefined || bucket.size === 0) continue;
      for (const key of [...bucket]) {
        const entry = this.entries.get(key)!;
        work += 1;
        if (entry.inProgress) continue;
        bucket.delete(key);
        this.entries.delete(key);
        taken.push([key, entry]);
      }
    }
    while (this.top >= 0 && (this.byExamined[this.top]?.size ?? 0) === 0) {
      this.top -= 1;
      work += 1;
    }
    return { taken, work };
  }
}
