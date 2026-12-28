/**
 * token-source.ts — tokens on demand, re-readable in another lexer mode (F12)
 * ==========================================================================
 *
 * The classic pipeline lexes the whole file, then parses the token array.
 * That forces the lexer to guess, before the parser has seen anything, how
 * to read tokens whose meaning depends on the grammar's position. In
 * ECMAScript, `/` after `)` is usually division, but in
 *
 *     if (ok) /re/.test(s)
 *
 * it starts a regular expression. F12 lets the parser correct the guess.
 * A `TokenSource` hands the parser one token at a time, and when the
 * grammar expects a token the guess did not produce, the parser asks the
 * source to read that token again in another lexer mode.
 *
 * ## The model
 *
 * The token stream is a pure function of two things: the source text, and
 * an **override map** from token index to lexer mode.
 *
 *     token[i] = lex one token from the state after token[i-1],
 *                in mode override[i] (or the active mode when unset)
 *
 * The buffer below is only a cache of that function, filled lazily as the
 * parser reads. Re-reading token i in mode M is three steps:
 *
 *     1. set override[i] = M, and drop overrides after i (their indices
 *        named tokens of the old stream, which no longer exists);
 *     2. rewind the lexer to its state before token i;
 *     3. drop the cached tokens from i on; they refill lazily.
 *
 * Undoing a re-read puts the old override entries back and does steps 2 and
 * 3 again. Lexing is deterministic, so the old tokens come back exactly and
 * never have to be stored: an undo record holds only override entries,
 * which are few (one per accepted re-read).
 *
 * ## Memory
 *
 * Rewinding needs the lexer's snapshot from before token i. Snapshots are
 * kept only for tokens that may be re-read (a kind named in some relex
 * rule's `from` list) and for tokens that already were, so memory grows
 * with those tokens, not with the file.
 *
 * ## One lexer, one parser
 *
 * The source must be the only thing that moves its lexer. Two ways around
 * that let a parse succeed on a suffix of the input (the Python port's
 * security review, #22360; this port, #22384): a lexer already partway
 * through its input (say, left there by an earlier parse that failed), and
 * a lexer moved by someone else between tokens. The constructor refuses the
 * first (`LexerInUseError`): the lexer's offset must be 0, and the source
 * claims it (`ResumableLexer.claim`), so no second source can take it. The
 * claim does not stop the caller, who still holds the lexer, so the source
 * also tracks where the lexer should be: an expected offset, 0 at the
 * start, the token's end after each token lexed, and the saved offset
 * whenever it restores a state (every saved state is kept with its
 * offset). Before it lexes or saves a state it checks the lexer is there,
 * and throws `LexerMovedError` when it is not. The check is by offset: a
 * state moved and put back to the same offset is not detected, and needs
 * no detecting, since every token is re-lexed from a state the source
 * restored itself.
 *
 * ## Dependencies
 *
 * The source drives any lexer with `snapshot`, `restore` and `nextToken`;
 * the shared `GrammarLexer` is one. Nothing here names a language.
 */

import type { Token } from "@coding-adventures/lexer";

/**
 * The lexer contract a `LexerTokenSource` needs. `GrammarLexer` from
 * `@coding-adventures/lexer` satisfies it; tests can pass anything else.
 */
export interface ResumableLexer<S> {
  /** Everything the next token depends on. */
  snapshot(): S;
  /** Return to a state `snapshot()` produced. */
  restore(state: S): void;
  /** Lex one token, in `mode` instead of the active one when given. */
  nextToken(mode?: string | null): Token;
  /**
   * Characters of the source consumed so far. Lexing a token must not
   * move it backwards; `restore` moves it to the snapshot's position.
   * Token sources charge each token by how far it moved.
   */
  offset(): number;
  /**
   * Mark the lexer as owned by one token source, for good: true the first
   * time, false ever after. A source refuses a lexer it cannot claim, so
   * two parsers never share one lexer.
   */
  claim(): boolean;
}

/**
 * Thrown when a token source is given a lexer that is not at the start of
 * its input, or that another source has already claimed.
 */
export class LexerInUseError extends Error {
  constructor(detail: string) {
    super(`The lexer is in use: a parser needs a fresh lexer of its own, at the start of its input (${detail})`);
    this.name = "LexerInUseError";
  }
}

/**
 * Thrown when the lexer is not at the offset where the token source left
 * it: something else moved it.
 */
export class LexerMovedError extends Error {
  constructor(at: number, expected: number) {
    super(`The lexer is not where the parser left it; something else moved it (offset ${at}, expected ${expected})`);
    this.name = "LexerMovedError";
  }
}

/** A lexer state the source saved, with the lexer's offset there. */
interface Saved<S> {
  readonly state: S;
  readonly at: number;
}

/** What undoing one accepted re-read needs: the index and the old overrides. */
export interface RelexUndo {
  readonly index: number;
  readonly saved: ReadonlyArray<readonly [number, string]>;
}

/**
 * Tokens for a parser, on demand, with re-reading (F12).
 *
 * Indices past the end return the last token (EOF).
 */
export interface TokenSource {
  /** The token at `index`, lexing up to it if needed. */
  tokenAt(index: number): Token;
  /**
   * Read token `index` again in lexer `mode`. Later tokens are dropped and
   * re-read lazily. Returns the new token and the record that undoes it.
   */
  relexAt(index: number, mode: string): { readonly token: Token; readonly undo: RelexUndo };
  /**
   * What `relexAt(index, mode)` would return, without changing anything.
   * A parser tries a reading with this first and commits with `relexAt`
   * only if it fits, so a reading that does not fit costs one token.
   */
  peekAt(index: number, mode: string): Token;
  /** Undo a `relexAt`. Records must be undone newest first. */
  undo(record: RelexUndo): void;
  /** Distinct tokens seen so far whose kind may be re-read; sizes the re-lex cap. */
  relexableCount(): number;
  /** Distinct token indices lexed so far (one past the highest); sizes the work budget. */
  tokensSeen(): number;
  /** The furthest source offset lexed so far; sizes the work budget too. */
  charsSeen(): number;
  /**
   * Work done so far, counted against the work budget: every token lexed
   * (re-lexing and peeks included) plus the characters it consumed, every
   * token taken from the reading cache, and every override entry moved by
   * `relexAt` or `undo`. A source must count all of its work that grows
   * with the input here, or the budget cannot bound it.
   */
  workCount(): number;
}

/** A `TokenSource` that lexes lazily with a `ResumableLexer`. */
export class LexerTokenSource<S> implements TokenSource {
  private readonly lexer: ResumableLexer<S>;
  private readonly relexable: ReadonlySet<string>;

  /** Cached tokens: token[i] for i < buffer.length. */
  private readonly buffer: Token[] = [];
  /**
   * Lexer state before token i, for tokens that may be re-read; a sparse
   * array, so dropping everything from i on is `length = i`.
   */
  private readonly snapshots: Array<Saved<S> | undefined> = [];
  /**
   * The override map as two parallel arrays sorted by token index, so
   * "the overrides from i on" is a binary search and a slice. (A Map plus
   * a scan made every re-read cost O(overrides): quadratic on a file with
   * one correction per statement.)
   */
  private readonly overrideAt: number[] = [];
  private readonly overrideMode: string[] = [];
  /** Work so far: tokens lexed and characters consumed, readings reused, overrides moved. */
  private work = 0;
  /** The furthest source offset lexed. */
  private charHigh = 0;
  /**
   * Readings already lexed at index i, by mode (null for the default),
   * with the lexer state after each. A reading depends only on the state
   * before token i, which changes only when an override before i does; so
   * entries survive a truncate at i and are dropped past it. Without this,
   * a parser that kept trying one position re-did the lexer's work there
   * every time: skipping a megabyte of whitespace, or a pattern scanning
   * to the end of the input and failing, for one unit of work each
   * (fifth security review: 24 s for 1 MB at 7% of the budget).
   */
  private readonly readings: Array<Map<string | null, { token: Token; after: Saved<S> }> | undefined> = [];
  /** The offset the lexer must be at: where this source left it. */
  private expected = 0;
  /**
   * The first error any call threw, kept: the source is then unusable. An
   * error can leave the lexer, the buffer and the overrides out of step
   * (say, a lexer that throws in the middle of a peek), and a caller that
   * caught it must not go on reading a stream that no longer matches the
   * input.
   */
  private broken: unknown = null;
  /** Index of the EOF token in the buffer, or -1 if not reached. */
  private eofIndex = -1;
  /** One past the highest index ever lexed; refills below it are not new. */
  private highWater = 0;
  /** Relexable tokens first lexed at a new index. */
  private relexableSeen = 0;

  /**
   * @param lexer - A lexer at the start of its input (offset 0) that no
   *   other source has claimed. The source claims it for good.
   * @param relexableKinds - Token types that relex rules may re-read (the
   *   union of every rule's `from` list).
   * @throws LexerInUseError when the lexer is not at offset 0 (checked
   *   first, so a refused lexer stays unclaimed) or is already claimed.
   */
  constructor(lexer: ResumableLexer<S>, relexableKinds: Iterable<string>) {
    this.lexer = lexer;
    const at = this.offset();
    if (at !== 0) throw new LexerInUseError(`offset ${at}`);
    if (lexer.claim() !== true) throw new LexerInUseError("another parser claimed it");
    this.relexable = new Set(relexableKinds);
  }

  tokenAt(index: number): Token {
    return this.guard(() => {
      this.fill(index);
      return this.buffer[Math.min(index, this.buffer.length - 1)];
    });
  }

  relexAt(index: number, mode: string): { token: Token; undo: RelexUndo } {
    return this.guard(() => this.relexAtUnguarded(index, mode));
  }

  private relexAtUnguarded(index: number, mode: string): { token: Token; undo: RelexUndo } {
    this.fill(index);
    if (index >= this.buffer.length || this.snapshots[index] === undefined) {
      throw new Error(`relexAt: token ${index} cannot be re-read`);
    }
    const saved = this.cutOverridesFrom(index);
    this.overrideAt.push(index);
    this.overrideMode.push(mode);
    this.truncate(index);
    return { token: this.tokenAt(index), undo: { index, saved } };
  }

  peekAt(index: number, mode: string): Token {
    return this.guard(() => this.peekAtUnguarded(index, mode));
  }

  private peekAtUnguarded(index: number, mode: string): Token {
    this.fill(index);
    const before = this.snapshots[index];
    if (index >= this.buffer.length || before === undefined) {
      throw new Error(`peekAt: token ${index} cannot be re-read`);
    }
    // Lex the one token from the state before it, then put the lexer back
    // where filling left it. Snapshots are plain values, so this changes
    // nothing the next fill depends on.
    const resume = this.save();
    this.restore(before);
    try {
      return this.lex(index, mode, true);
    } finally {
      this.restore(resume);
    }
  }

  undo(record: RelexUndo): void {
    this.guard(() => this.undoUnguarded(record));
  }

  private undoUnguarded(record: RelexUndo): void {
    this.cutOverridesFrom(record.index);
    this.work += record.saved.length;
    for (const [k, mode] of record.saved) {
      this.overrideAt.push(k);
      this.overrideMode.push(mode);
    }
    this.truncate(record.index);
  }

  relexableCount(): number {
    return this.relexableSeen;
  }

  tokensSeen(): number {
    return this.highWater;
  }

  workCount(): number {
    return this.work;
  }

  charsSeen(): number {
    return this.charHigh;
  }

  /**
   * Lex token `at` in `mode` from the lexer's current state, which must be
   * the state before token `at`. A reading already in the cache is reused
   * (one unit of work); otherwise lexing costs one unit plus the
   * characters consumed. Readings of tokens that may be re-read are cached.
   */
  private lex(at: number, mode: string | null, cache: boolean): Token {
    const known = this.readings[at]?.get(mode);
    if (known !== undefined) {
      this.restore(known.after);
      this.work += 1;
      return known.token;
    }
    const start = this.place();
    const token = this.lexer.nextToken(mode);
    const end = this.offset();
    if (end < start) {
      throw new Error(`ResumableLexer.offset() moved backwards (${start} -> ${end})`);
    }
    this.expected = end;
    this.work += 1 + (end - start);
    if (end > this.charHigh) this.charHigh = end;
    if (cache || this.relexable.has(token.type)) {
      let byMode = this.readings[at];
      if (byMode === undefined) {
        byMode = new Map();
        this.readings[at] = byMode;
      }
      byMode.set(mode, { token, after: { state: this.lexer.snapshot(), at: end } });
    }
    return token;
  }

  /** The lexer's offset, checked: a bad value would break the accounting. */
  private offset(): number {
    const at = this.lexer.offset();
    if (!Number.isSafeInteger(at) || at < 0) {
      throw new Error(`ResumableLexer.offset() returned ${String(at)}`);
    }
    return at;
  }

  /**
   * Run one public operation. After any error the source is broken for
   * good: every later call throws that first error again.
   */
  private guard<T>(operation: () => T): T {
    if (this.broken !== null) throw this.broken;
    try {
      return operation();
    } catch (error) {
      this.broken = error;
      throw error;
    }
  }

  /** The lexer's offset, which must be where this source left it. */
  private place(): number {
    const at = this.offset();
    if (at !== this.expected) throw new LexerMovedError(at, this.expected);
    return at;
  }

  /** The lexer's state now, which must be where this source left it. */
  private save(): Saved<S> {
    const at = this.place();
    return { state: this.lexer.snapshot(), at };
  }

  /** Put the lexer back in a state this source saved. */
  private restore(saved: Saved<S>): void {
    this.lexer.restore(saved.state);
    this.expected = saved.at;
  }

  /** Lex until the buffer holds `index` or EOF. */
  private fill(index: number): void {
    while (this.buffer.length <= index && this.eofIndex < 0) {
      const at = this.buffer.length;
      const before = this.save();
      const mode = this.modeAt(at);
      const token = this.lex(at, mode, mode !== null);
      this.buffer.push(token);
      const kindRelexable = this.relexable.has(token.type);
      if (kindRelexable || mode !== null) {
        this.snapshots[at] = before;
      }
      if (at >= this.highWater) {
        this.highWater = at + 1;
        if (kindRelexable) this.relexableSeen += 1;
      }
      if (token.type === "EOF") this.eofIndex = at;
    }
  }

  /**
   * Rewind to the state before token `index` and drop the tokens from
   * there on. The snapshot exists: `index` is a token that was re-read or
   * may be, and filling up to it stored its snapshot.
   */
  private truncate(index: number): void {
    this.fill(index);
    const before = this.snapshots[index];
    if (before === undefined) {
      throw new Error(`relex: no lexer state recorded before token ${index}`);
    }
    this.restore(before);
    this.buffer.length = index;
    if (this.snapshots.length > index) this.snapshots.length = index;
    // Readings at `index` are still valid: the state before it is unchanged.
    if (this.readings.length > index + 1) this.readings.length = index + 1;
    if (this.eofIndex >= index) this.eofIndex = -1;
  }

  /** First position in `overrideAt` whose index is >= `index`. */
  private overrideSearch(index: number): number {
    let lo = 0;
    let hi = this.overrideAt.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.overrideAt[mid] < index) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  /** The mode token `index` is read in: its override, or null. */
  private modeAt(index: number): string | null {
    const k = this.overrideSearch(index);
    return k < this.overrideAt.length && this.overrideAt[k] === index ? this.overrideMode[k] : null;
  }

  /** Remove and return the overrides at `index` and after, in index order. */
  private cutOverridesFrom(index: number): Array<readonly [number, string]> {
    const k = this.overrideSearch(index);
    const cut: Array<readonly [number, string]> = [];
    for (let j = k; j < this.overrideAt.length; j++) {
      cut.push([this.overrideAt[j], this.overrideMode[j]]);
    }
    this.overrideAt.length = k;
    this.overrideMode.length = k;
    // Moving overrides grows with the input; uncharged, a walk that tried
    // a re-read at every token below n live overrides cost O(n^2).
    this.work += cut.length;
    return cut;
  }
}
