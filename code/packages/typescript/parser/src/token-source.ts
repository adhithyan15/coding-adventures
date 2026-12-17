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
  /** Undo a `relexAt`. Records must be undone newest first. */
  undo(record: RelexUndo): void;
  /** Distinct tokens seen so far whose kind may be re-read; sizes the re-lex cap. */
  relexableCount(): number;
}

/** A `TokenSource` that lexes lazily with a `ResumableLexer`. */
export class LexerTokenSource<S> implements TokenSource {
  private readonly lexer: ResumableLexer<S>;
  private readonly relexable: ReadonlySet<string>;

  /** Cached tokens: token[i] for i < buffer.length. */
  private readonly buffer: Token[] = [];
  /** Lexer state before token i, for tokens that may be re-read. */
  private readonly snapshots = new Map<number, S>();
  /** Token index -> lexer mode to read it in. */
  private readonly overrides = new Map<number, string>();
  /** Index of the EOF token in the buffer, or -1 if not reached. */
  private eofIndex = -1;
  /** One past the highest index ever lexed; refills below it are not new. */
  private highWater = 0;
  /** Relexable tokens first lexed at a new index. */
  private relexableSeen = 0;

  /**
   * @param lexer - A lexer positioned at the start of its input.
   * @param relexableKinds - Token types that relex rules may re-read (the
   *   union of every rule's `from` list).
   */
  constructor(lexer: ResumableLexer<S>, relexableKinds: Iterable<string>) {
    this.lexer = lexer;
    this.relexable = new Set(relexableKinds);
  }

  tokenAt(index: number): Token {
    this.fill(index);
    return this.buffer[Math.min(index, this.buffer.length - 1)];
  }

  relexAt(index: number, mode: string): { token: Token; undo: RelexUndo } {
    this.fill(index);
    if (index >= this.buffer.length || !this.snapshots.has(index)) {
      throw new Error(`relexAt: token ${index} cannot be re-read`);
    }
    const saved = this.overridesFrom(index);
    for (const [k] of saved) this.overrides.delete(k);
    this.overrides.set(index, mode);
    this.truncate(index);
    return { token: this.tokenAt(index), undo: { index, saved } };
  }

  undo(record: RelexUndo): void {
    for (const [k] of this.overridesFrom(record.index)) this.overrides.delete(k);
    for (const [k, mode] of record.saved) this.overrides.set(k, mode);
    this.truncate(record.index);
  }

  relexableCount(): number {
    return this.relexableSeen;
  }

  /** Lex until the buffer holds `index` or EOF. */
  private fill(index: number): void {
    while (this.buffer.length <= index && this.eofIndex < 0) {
      const at = this.buffer.length;
      const before = this.lexer.snapshot();
      const token = this.lexer.nextToken(this.overrides.get(at) ?? null);
      this.buffer.push(token);
      const kindRelexable = this.relexable.has(token.type);
      if (kindRelexable || this.overrides.has(at)) {
        this.snapshots.set(at, before);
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
    const before = this.snapshots.get(index);
    if (before === undefined) {
      throw new Error(`relex: no lexer state recorded before token ${index}`);
    }
    this.lexer.restore(before);
    this.buffer.length = index;
    for (const k of [...this.snapshots.keys()]) {
      if (k >= index) this.snapshots.delete(k);
    }
    if (this.eofIndex >= index) this.eofIndex = -1;
  }

  /** Override entries at `index` and after, in index order. */
  private overridesFrom(index: number): Array<readonly [number, string]> {
    return [...this.overrides.entries()]
      .filter(([k]) => k >= index)
      .sort((a, b) => a[0] - b[0]);
  }
}
