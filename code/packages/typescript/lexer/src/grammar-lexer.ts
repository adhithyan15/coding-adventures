/**
 * Grammar-Driven Lexer — Tokenization from .tokens Files
 * =======================================================
 *
 * The hand-written `tokenize` function in `tokenizer.ts` hardcodes which
 * characters map to which tokens. That works well for a single language,
 * but what if you want to tokenize Python *and* Ruby *and* JavaScript
 * with the same codebase? You would need to rewrite the character-
 * dispatching logic for each language.
 *
 * This module takes a different approach, inspired by classic tools like
 * [Lex](https://en.wikipedia.org/wiki/Lex_(software)) and
 * [Flex](https://en.wikipedia.org/wiki/Flex_(lexical_analyser_generator)).
 * Instead of hardcoding patterns in TypeScript, we read token definitions
 * from a `.tokens` file (parsed by the `grammar-tools` package) and use
 * those definitions to drive tokenization at runtime.
 *
 * Extensions for Starlark/Python-like Languages
 * ----------------------------------------------
 *
 * Beyond basic regex-driven tokenization, this module supports:
 *
 * - **Skip patterns**: Whitespace and comment patterns that are consumed
 *   without producing tokens (defined in the `skip:` section of .tokens).
 * - **Type aliases**: A token definition like `STRING_DQ -> STRING` emits
 *   tokens with type "STRING" instead of "STRING_DQ".
 * - **Reserved keywords**: Identifiers that must not appear in source code
 *   (e.g., `class` and `import` in Starlark). Raises LexerError on match.
 * - **Indentation mode**: For Python-like languages, tracks indentation
 *   levels and emits synthetic INDENT/DEDENT/NEWLINE tokens.
 *
 * Pattern Groups and On-Token Callbacks
 * --------------------------------------
 *
 * Pattern groups enable **context-sensitive lexing**. A grammar can define
 * named groups of patterns (e.g., a "tag" group for XML attributes) that
 * are only active when the group is at the top of the lexer's group stack.
 *
 * The lexer maintains a stack of group names, starting with "default".
 * An **on-token callback** can push/pop groups, emit synthetic tokens,
 * suppress the current token, or toggle skip pattern processing. This
 * enables lexing of context-sensitive languages like XML/HTML where
 * different parts of the input require different token patterns.
 *
 * Example — XML-like lexing:
 *
 *     // Grammar defines "default" patterns (TEXT, OPEN_TAG) and a
 *     // "tag" group (TAG_NAME, EQUALS, VALUE, TAG_CLOSE).
 *     const lexer = new GrammarLexer(source, grammar);
 *     lexer.setOnToken((token, ctx) => {
 *       if (token.type === "OPEN_TAG") ctx.pushGroup("tag");
 *       if (token.type === "TAG_CLOSE") ctx.popGroup();
 *     });
 *     const tokens = lexer.tokenize();
 */

import type {
  ModeTransition,
  RegionBracket,
  TokenGrammar,
  TransitionAction,
} from "@coding-adventures/grammar-tools";
import { MAX_REGION_FRAMES, REGION_BRACKETS } from "@coding-adventures/grammar-tools";

import type { Token, Trivia } from "./token.js";
import { TOKEN_CONTEXT_KEYWORD, TOKEN_PRECEDED_BY_NEWLINE, TOKEN_PRECEDED_BY_SPACE } from "./token.js";
import { LexerError } from "./tokenizer.js";
import { PersistentStack } from "./persistent-stack.js";

const TOKEN_GAP_FLAGS = TOKEN_PRECEDED_BY_SPACE | TOKEN_PRECEDED_BY_NEWLINE;

// ---------------------------------------------------------------------------
// Compiled Pattern
// ---------------------------------------------------------------------------

/**
 * A compiled token pattern — ready for regex matching.
 *
 * Each compiled pattern pairs a token name (like "NUMBER" or "TAG_NAME")
 * with a RegExp object. The optional `alias` field maps the definition
 * name to a different token type for emission (e.g., STRING_DQ -> STRING).
 */
interface CompiledPattern {
  readonly name: string;
  readonly pattern: RegExp;
  readonly alias?: string;
}

// ---------------------------------------------------------------------------
// Escape helper for literal patterns
// ---------------------------------------------------------------------------

/**
 * Escape special regex characters in a literal pattern string.
 *
 * When a `.tokens` file defines a literal pattern like `"+"`, we need to
 * escape the `+` so it is treated as a literal character in the regex,
 * not as a quantifier. This function handles all regex-special characters.
 */
function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * JavaScript RegExp does not support scoped inline flags such as
 * `(?i:comment)`, but several shared grammar files use that portable
 * notation for a small literal prefix inside an otherwise case-sensitive
 * pattern. Lower those groups into character classes before compilation.
 */
function lowerScopedCaseInsensitiveGroups(pattern: string): string {
  return pattern.replace(/\(\?i:([^()]+)\)/g, (_match, body: string) =>
    body.replace(/[A-Za-z]/g, (ch) => `[${ch.toLowerCase()}${ch.toUpperCase()}]`),
  );
}

function compileGrammarRegExp(patternSource: string, flags: string): RegExp {
  return new RegExp(lowerScopedCaseInsensitiveGroups(patternSource), `${flags}y`);
}

// ---------------------------------------------------------------------------
// Token Type Resolution
// ---------------------------------------------------------------------------

/**
 * Resolve a grammar token name and matched value to a token type string.
 *
 * The resolution follows a priority order:
 *
 * 1. **Reserved keyword check**: If the token is a NAME and the value is
 *    a reserved keyword, throw a LexerError immediately.
 * 2. **Keyword detection**: If the token is a NAME and the value is a
 *    keyword, return "KEYWORD" (promoting the NAME to a keyword token).
 * 3. **Alias resolution**: If the definition has an alias, use it.
 * 4. **Direct name**: Use the definition name as-is.
 */
function resolveTokenType(
  tokenName: string,
  value: string,
  keywordSet: ReadonlySet<string>,
  reservedSet: ReadonlySet<string>,
  alias: string | undefined,
  line: number,
  column: number,
): string {
  // Reserved keyword check — these are hard errors
  if (tokenName === "NAME" && reservedSet.has(value)) {
    throw new LexerError(
      `Reserved keyword '${value}' cannot be used as an identifier`,
      line,
      column,
    );
  }

  // Regular keyword check — promote NAME to KEYWORD
  if (tokenName === "NAME" && keywordSet.has(value)) {
    return "KEYWORD";
  }

  // Alias takes precedence
  if (alias) {
    return alias;
  }

  return tokenName;
}

// ---------------------------------------------------------------------------
// Escape Sequence Processing
// ---------------------------------------------------------------------------

/**
 * Process escape sequences in a string value.
 *
 * Handles the standard escape sequences: `\n` (newline), `\t` (tab),
 * `\\` (literal backslash), `\"` (literal double quote). Unknown escape
 * sequences pass through the escaped character (e.g., `\x` becomes `x`).
 */
function processEscapes(s: string): string {
  const result: string[] = [];
  let i = 0;

  while (i < s.length) {
    if (s[i] === "\\" && i + 1 < s.length) {
      const escapeMap: Record<string, string> = {
        n: "\n",
        t: "\t",
        "\\": "\\",
        '"': '"',
      };
      const nextChar = s[i + 1];
      result.push(escapeMap[nextChar] ?? nextChar);
      i += 2;
    } else {
      result.push(s[i]);
      i += 1;
    }
  }

  return result.join("");
}

// ---------------------------------------------------------------------------
// F12: one-token-at-a-time lexing types
// ---------------------------------------------------------------------------

/**
 * The token type F12's `nextToken()` returns for a character that no
 * pattern matches. The parser fails on it only if it needs that token.
 */
export const LEX_ERROR = "LEX_ERROR";

/**
 * Everything the next token depends on (F12): position, line and column,
 * the group stack, the skip flag, the last token, bracket depths, trivia
 * waiting for the next token, the counters, and whether a LEX_ERROR has
 * ended the stream.
 * Immutable: restoring one never changes it.
 *
 * Taking one is O(1) in the nesting depth. The group stack is persistent
 * (see `persistent-stack.ts`): the snapshot keeps a reference to the
 * lexer's current stack node, which no later push, pop or set-mode can
 * change, so snapshots taken at the same depth share every node. The
 * `groupStack` array below is only a *view*, built from those nodes the
 * first time it is read (and then shared by every snapshot holding the
 * same node); the lexer itself never reads it.
 */
export interface LexerSnapshot {
  readonly pos: number;
  /** F10 regions: the open region frames, innermost last. */
  readonly regionFrames: readonly RegionFrame[];
  readonly line: number;
  readonly column: number;
  /** The group stack, bottom first. Built on first read: O(depth) once. */
  readonly groupStack: readonly string[];
  readonly skipEnabled: boolean;
  readonly lastEmittedToken: Token | null;
  readonly bracketDepths: Readonly<{ paren: number; bracket: number; brace: number }>;
  readonly pendingTrivia: readonly Trivia[];
  readonly pendingGapFlags?: number;
  readonly nextTokenIndex: number;
  readonly emittedCount: number;
  /**
   * Whether a LEX_ERROR ended the stream before this point. Restoring a
   * snapshot taken after the error keeps returning EOF; one taken before
   * it lexes on normally.
   */
  readonly stoppedAtLexError: boolean;
}

/** The `pendingTrivia` of a snapshot taken with none waiting: one shared value. */
const NO_TRIVIA: readonly Trivia[] = Object.freeze([]);

/**
 * The array view of a group stack, built the first time some snapshot's
 * `groupStack` is read. Keyed by the node, so every snapshot sharing that
 * node shares the view too; weak, so a view lives only as long as its node.
 */
const GROUP_STACK_VIEWS = new WeakMap<PersistentStack<string>, readonly string[]>();

/**
 * The frozen object `snapshot()` hands out. A class rather than an object
 * literal so every snapshot has the same shape and no per-snapshot closure:
 * a parser may take one before every token, so each must be small.
 *
 *   own fields   pos, line, column, skipEnabled, ... (O(1) each)
 *   #groupStack  the shared persistent stack node (private, O(1))
 *   groupStack   a getter on the prototype: the array view, built lazily
 *
 * The private field is reachable only through this class. Being an
 * instance is not what makes a snapshot restorable, though: anyone holding
 * a snapshot can reach this constructor through `.constructor`, so
 * `restore()` still accepts only the objects its own `snapshot()` issued.
 */
class FrozenLexerSnapshot implements LexerSnapshot {
  readonly pos: number;
  readonly line: number;
  readonly column: number;
  readonly skipEnabled: boolean;
  readonly lastEmittedToken: Token | null;
  readonly bracketDepths: Readonly<{ paren: number; bracket: number; brace: number }>;
  readonly pendingTrivia: readonly Trivia[];
  readonly pendingGapFlags: number;
  readonly nextTokenIndex: number;
  readonly emittedCount: number;
  readonly stoppedAtLexError: boolean;
  readonly regionFrames: readonly RegionFrame[];
  readonly #groupStack: PersistentStack<string>;

  constructor(fields: Omit<LexerSnapshot, "groupStack">, groupStack: PersistentStack<string>) {
    this.pos = fields.pos;
    this.line = fields.line;
    this.column = fields.column;
    this.skipEnabled = fields.skipEnabled;
    this.lastEmittedToken = fields.lastEmittedToken;
    this.bracketDepths = fields.bracketDepths;
    this.pendingTrivia = fields.pendingTrivia;
    this.pendingGapFlags = fields.pendingGapFlags ?? 0;
    this.nextTokenIndex = fields.nextTokenIndex;
    this.emittedCount = fields.emittedCount;
    this.stoppedAtLexError = fields.stoppedAtLexError;
    this.regionFrames = fields.regionFrames;
    this.#groupStack = groupStack;
    Object.freeze(this);
  }

  /** The group stack, bottom first: O(depth) the first time, then cached. */
  get groupStack(): readonly string[] {
    let view = GROUP_STACK_VIEWS.get(this.#groupStack);
    if (view === undefined) {
      view = Object.freeze(this.#groupStack.toArray());
      GROUP_STACK_VIEWS.set(this.#groupStack, view);
    }
    return view;
  }

  /** The shared stack node of a snapshot of this class, else `undefined`. */
  static groupStackNode(state: LexerSnapshot): PersistentStack<string> | undefined {
    return state instanceof FrozenLexerSnapshot ? state.#groupStack : undefined;
  }
}

/**
 * @internal For tests only (not exported from the package entry): the
 * persistent group-stack node a snapshot holds, so a test can prove that
 * snapshots share nodes rather than copy them.
 */
export function snapshotGroupStackNode(
  state: LexerSnapshot,
): PersistentStack<string> | undefined {
  return FrozenLexerSnapshot.groupStackNode(state);
}

/**
 * One open region (F10 regions amendment), pushed by `open-region GROUP on
 * KIND` and popped by `close-region`.
 *
 * `depth` is the lexer's depth for bracket kind `kind` just after the
 * token that opened the region was counted. Whenever the lexer is back at
 * exactly that depth, `group`'s patterns are tried first. Frozen, so a
 * snapshot can share it.
 *
 * Walking through `` `a${ {x: 1}.x }b` `` with
 * `on TEMPLATE_HEAD -> open-region template on brace`:
 *
 * | Input     | Brace depth | Frame applies? | Token            |
 * |-----------|-------------|----------------|------------------|
 * | `` `a${ ``| 0           | (opens d = 0)  | TEMPLATE_HEAD    |
 * | `{`       | 0           | yes, no match  | LBRACE           |
 * | `x: 1`    | 1           | no             | NAME COLON NUM   |
 * | `}`       | 1           | no             | RBRACE           |
 * | `.x`      | 0           | yes, no match  | DOT NAME         |
 * | `` }b` `` | 0           | yes, matches   | TEMPLATE_TAIL    |
 *
 * The region's own `{`/`}` live inside multi-character tokens, so they
 * never move the depth: that is what makes `d` the closer's depth.
 */
export interface RegionFrame {
  readonly group: string;
  readonly kind: RegionBracket;
  readonly depth: number;
}

/** The character that closes each bracket kind a region can be scoped to. */
const CLOSING_BRACKET: Readonly<Record<RegionBracket, string>> = Object.freeze({
  paren: ")",
  bracket: "]",
  brace: "}",
});

/**
 * Refuse an `open_region` action that `parseTokenGrammar` could never have
 * produced: no group, or a bracket kind other than paren/bracket/brace.
 *
 * A grammar built by hand or loaded from data skips the parser. Without
 * this check a bracket such as `"toString"` would make the frame's depth a
 * function, the depth test would never fail, and the region would apply
 * everywhere: wrong tokens, silently. Refusing at construction fails closed.
 */
function assertRegionAction(action: TransitionAction, lineNumber: number): void {
  if (action.kind !== "open_region") return;
  if (
    typeof action.target !== "string" ||
    action.target === "" ||
    !(REGION_BRACKETS as readonly unknown[]).includes(action.bracket)
  ) {
    throw new Error(
      `open-region on line ${lineNumber} needs a group and one of ` +
        `${REGION_BRACKETS.join("/")}`,
    );
  }
}

// ---------------------------------------------------------------------------
// On-Token Callback Type
// ---------------------------------------------------------------------------

/**
 * Signature for on-token callbacks.
 *
 * The callback receives the matched token and a `LexerContext` that
 * provides controlled access to group stack manipulation, token emission,
 * suppression, lookahead, and skip pattern toggling.
 *
 * The callback is NOT invoked for:
 * - Skip pattern matches (they produce no tokens)
 * - Tokens emitted via `ctx.emit()` (prevents infinite loops)
 * - The EOF token
 */
export type OnTokenCallback = (token: Token, ctx: LexerContext) => void;

export interface GrammarLexerOptions {
  readonly preserveSourceInfo?: boolean;
  /** Record F11 leading whitespace and line-terminator flags on matched tokens. */
  readonly preserveTokenGaps?: boolean;
  /** Maximum number of emitted tokens, including EOF. */
  readonly maxTokens?: number;
}

// ---------------------------------------------------------------------------
// Lexer Context — Callback Interface for Group Transitions
// ---------------------------------------------------------------------------

/**
 * Interface that on-token callbacks use to control the lexer.
 *
 * When a callback is registered via `GrammarLexer.setOnToken()`, it
 * receives a `LexerContext` on every token match. The context provides
 * controlled access to the group stack, token emission, and skip control.
 *
 * Methods that modify state (push/pop/emit/suppress) take effect **after**
 * the callback returns — they do not interrupt the current match.
 *
 * Think of the context as a "request form" that the callback fills out.
 * The lexer's main loop reads the form after the callback returns and
 * applies the requested actions in order:
 *
 * 1. Suppress the current token (if requested)
 * 2. Append any emitted synthetic tokens
 * 3. Apply group stack changes (push/pop)
 * 4. Toggle skip processing (if requested)
 *
 * Example — XML lexer callback:
 *
 *     function xmlHook(token: Token, ctx: LexerContext): void {
 *       if (token.type === "OPEN_TAG_START") {
 *         ctx.pushGroup("tag");
 *       } else if (token.type === "TAG_CLOSE" || token.type === "SELF_CLOSE") {
 *         ctx.popGroup();
 *       }
 *     }
 */
export class LexerContext {
  /** @internal Reference to the lexer (for reading group stack state). */
  private readonly _lexer: GrammarLexer;

  /** @internal The full source string being tokenized. */
  private readonly _source: string;

  /** @internal Position in the source immediately after the current token. */
  private readonly _posAfter: number;

  /** @internal Whether the current token should be suppressed from output. */
  _suppressed: boolean = false;

  /** @internal Synthetic tokens to inject after the current one. */
  _emitted: Token[] = [];

  /** @internal Group stack actions recorded by the callback: ("push", name) or ("pop", ""). */
  _groupActions: Array<[string, string]> = [];

  /** @internal New skip-enabled state, or null if unchanged. */
  _skipEnabled: boolean | null = null;

  /** @internal The most recently emitted token (for lookbehind). */
  private readonly _previousToken: Token | null;

  /** @internal The current token's line number (for newline detection). */
  private readonly _currentTokenLine: number;

  constructor(
    lexer: GrammarLexer,
    source: string,
    posAfterToken: number,
    previousToken: Token | null,
    currentTokenLine: number,
  ) {
    this._lexer = lexer;
    this._source = source;
    this._posAfter = posAfterToken;
    this._previousToken = previousToken;
    this._currentTokenLine = currentTokenLine;
  }

  /**
   * Push a pattern group onto the stack.
   *
   * The pushed group becomes active for the **next** token match.
   * Throws an Error if the group name is not defined in the grammar.
   *
   * Multiple pushes in a single callback are applied in order, so you
   * can stack multiple groups if needed (though this is rare).
   */
  pushGroup(groupName: string): void {
    if (!this._lexer.hasGroup(groupName)) {
      throw new Error(
        `Unknown pattern group: '${groupName}'. ` +
        `Available groups: ${this._lexer.availableGroups().sort().join(", ")}`,
      );
    }
    this._groupActions.push(["push", groupName]);
  }

  /**
   * Pop the current group from the stack.
   *
   * If only the "default" group remains (stack depth = 1), this is a
   * no-op. The default group is the floor and cannot be popped — this
   * prevents accidental stack underflow in recursive structures.
   */
  popGroup(): void {
    this._groupActions.push(["pop", ""]);
  }

  /**
   * Return the name of the currently active group.
   *
   * The active group is the top of the group stack. When no groups
   * have been pushed, this is always "default".
   */
  activeGroup(): string {
    return this._lexer.activeGroup();
  }

  /**
   * Return the depth of the group stack (always >= 1).
   *
   * A depth of 1 means only the "default" group is on the stack.
   * A depth of 2 means one group has been pushed on top of default.
   */
  groupStackDepth(): number {
    return this._lexer.groupStackDepth();
  }

  /**
   * Inject a synthetic token after the current one.
   *
   * Emitted tokens do NOT trigger the callback (this prevents infinite
   * loops — a callback that emits tokens which trigger the callback
   * which emits more tokens...). Multiple `emit()` calls produce
   * tokens in call order.
   */
  emit(token: Token): void {
    this._emitted.push(token);
  }

  /**
   * Suppress the current token — do not include it in output.
   *
   * Combined with `emit()`, this enables **token replacement**: suppress
   * the original token and emit a modified version in its place.
   */
  suppress(): void {
    this._suppressed = true;
  }

  /**
   * Peek at a source character past the current token.
   *
   * This provides lookahead capability without advancing the lexer's
   * position. Useful for making group-switching decisions based on
   * what comes next in the source.
   *
   * @param offset - Number of characters ahead (1 = immediately after token).
   * @returns The character, or empty string if past EOF.
   */
  peek(offset: number = 1): string {
    const idx = this._posAfter + offset - 1;
    if (idx >= 0 && idx < this._source.length) {
      return this._source[idx];
    }
    return "";
  }

  /**
   * Peek at the next `length` characters past the current token.
   *
   * Returns a substring starting immediately after the current token.
   * If fewer than `length` characters remain, returns whatever is left.
   */
  peekStr(length: number): string {
    return this._source.slice(this._posAfter, this._posAfter + length);
  }

  /**
   * Toggle skip pattern processing.
   *
   * When disabled, skip patterns (whitespace, comments) are not tried.
   * This is useful for groups where whitespace is significant — for
   * example, CDATA sections in XML where spaces must be preserved
   * as part of the content rather than being silently consumed.
   */
  setSkipEnabled(enabled: boolean): void {
    this._skipEnabled = enabled;
  }

  // -----------------------------------------------------------------------
  // Extension: Token Lookbehind
  // -----------------------------------------------------------------------

  /**
   * Return the most recently emitted token, or null at the start of input.
   *
   * "Emitted" means the token actually made it into the output list —
   * suppressed tokens are not counted. This provides **lookbehind**
   * capability for context-sensitive decisions.
   *
   * For example, in JavaScript `/` is a regex literal after `=`, `(`
   * or `,` but a division operator after `)`, `]`, identifiers, or
   * numbers. The callback can check `ctx.previousToken()?.type` to
   * decide which interpretation to use.
   *
   * @returns The last token in the output list, or null if no tokens
   *          have been emitted yet.
   */
  previousToken(): Token | null {
    return this._previousToken;
  }

  // -----------------------------------------------------------------------
  // Extension: Bracket Depth Tracking
  // -----------------------------------------------------------------------

  /**
   * Return the current nesting depth for a specific bracket type,
   * or the total depth across all types if no argument is given.
   *
   * Depth starts at 0 and increments on each opener (`(`, `[`, `{`),
   * decrements on each closer (`)`, `]`, `}`). The count never goes
   * below 0 — unmatched closers are clamped.
   *
   * This is essential for template literal interpolation in languages
   * like JavaScript, Kotlin, and Ruby, where `}` at brace-depth 0
   * closes the interpolation rather than being part of a nested
   * expression.
   *
   * @param kind - Optional bracket type to query. If omitted, returns
   *               the sum of all three depths.
   */
  bracketDepth(kind?: "paren" | "bracket" | "brace"): number {
    return this._lexer.bracketDepth(kind);
  }

  // -----------------------------------------------------------------------
  // Extension: Newline Detection
  // -----------------------------------------------------------------------

  /**
   * Return true if a newline appeared between the previous token
   * and the current token (i.e., they are on different lines).
   *
   * This is used by languages with automatic semicolon insertion
   * (JavaScript, Go) to detect line breaks that trigger implicit
   * statement termination. The lexer exposes this as a convenience
   * so callbacks and post-tokenize hooks can set the
   * `TOKEN_PRECEDED_BY_NEWLINE` flag on tokens that need it.
   *
   * Returns false if there is no previous token (start of input).
   */
  precededByNewline(): boolean {
    if (this._previousToken === null) return false;
    return this._previousToken.line < this._currentTokenLine;
  }
}

// ---------------------------------------------------------------------------
// The Grammar-Driven Lexer (Class-Based)
// ---------------------------------------------------------------------------

/**
 * A lexer driven by a `TokenGrammar` (parsed from a `.tokens` file).
 *
 * Instead of hardcoded character-matching logic, this lexer:
 *
 * 1. Compiles each token definition's pattern into a regex.
 * 2. At each position, tries each regex in definition order (first match wins).
 * 3. Emits a `Token` with the matched type and value.
 *
 * The `GrammarLexer` class extends the basic `grammarTokenize` function
 * with two powerful features:
 *
 * - **Pattern groups**: Named sets of patterns that can be activated/
 *   deactivated via a stack. This enables context-sensitive lexing where
 *   different parts of the input use different token patterns.
 *
 * - **On-token callbacks**: A hook that fires after each token match,
 *   allowing external code to push/pop groups, emit synthetic tokens,
 *   suppress tokens, or toggle skip pattern processing.
 *
 * Usage:
 *
 *     import { parseTokenGrammar } from "@coding-adventures/grammar-tools";
 *     import { GrammarLexer } from "@coding-adventures/lexer";
 *
 *     const grammar = parseTokenGrammar(source);
 *     const lexer = new GrammarLexer("<div class=\"main\">hello</div>", grammar);
 *     lexer.setOnToken((token, ctx) => {
 *       if (token.type === "OPEN_TAG") ctx.pushGroup("tag");
 *       if (token.type === "TAG_CLOSE") ctx.popGroup();
 *     });
 *     const tokens = lexer.tokenize();
 */
export class GrammarLexer {
  // -- Source and position tracking --

  /** The complete source code string being tokenized. */
  private _source: string;

  /** Current position (index) in the source string. */
  private _pos: number = 0;

  /** Current line number (1-based), for error reporting. */
  private _line: number = 1;

  /** Current column number (1-based), for error reporting. */
  private _column: number = 1;

  // -- Grammar metadata --

  /** The TokenGrammar that defines which tokens to recognize. */
  private readonly _grammar: TokenGrammar;

  /** Pre-computed set of keywords for O(1) lookup. */
  private readonly _keywordSet: ReadonlySet<string>;

  /** Reserved keywords that cause lex errors. */
  private readonly _reservedSet: ReadonlySet<string>;

  /** Whether the grammar has skip patterns defined. */
  private readonly _hasSkipPatterns: boolean;

  /** Whether indentation mode is active. */
  private readonly _indentationMode: boolean;

  /** Whether Haskell-style layout mode is active. */
  private readonly _layoutMode: boolean;

  /**
   * Whether token matching is case-sensitive.
   *
   * When true (the default), the source is matched as-is. When false,
   * the source is lowercased before matching so that patterns written
   * in lowercase will match input regardless of case.
   */
  private readonly _caseSensitive: boolean;

  /**
   * Whether keyword matching is case-insensitive (from `grammar.caseInsensitive`).
   *
   * When true, NAME tokens are checked against the keyword set using their
   * uppercased form, and keyword tokens are emitted with their value normalized
   * to uppercase. Non-keyword identifiers retain their original casing.
   */
  private readonly _caseInsensitive: boolean;

  // -- Compiled patterns --

  /** Default group compiled patterns, in priority order. */
  private readonly _patterns: CompiledPattern[];

  /** Compiled skip patterns (comments, whitespace). */
  private readonly _skipPatterns: CompiledPattern[];

  /** Compiled patterns per group. "default" + named groups. */
  private readonly _groupPatterns: Record<string, CompiledPattern[]>;

  /** Maps definition names to their aliases (e.g., STRING_DQ -> STRING). */
  private readonly _aliasMap: Record<string, string>;

  // -- Group stack and callback --

  /**
   * The group stack. Bottom is the configured start mode (F10);
   * "default" for grammars without a `start_mode:`. Top is the active
   * group whose patterns are tried during token matching.
   *
   * Persistent (F12): a push, pop or set-mode replaces this reference
   * with a new stack and never changes a node, so a snapshot can share
   * the current stack instead of copying it. The bottom entry is the
   * floor: `pop()` never removes it.
   */
  private _groupStack: PersistentStack<string> = PersistentStack.of("default");

  // -- F10: declarative lexer mode transitions --

  /**
   * Mode-transition rules from the grammar. Empty when the grammar
   * has no `transitions:` section, in which case `_applyTransitions`
   * is a no-op and behavior is identical to F04.
   */
  private readonly _transitions: readonly ModeTransition[];

  /**
   * Configured start mode (`start_mode:` directive). Used to
   * initialize the group stack and to reset it between `tokenize()`
   * calls. Defaults to `"default"` when unset or unrecognized.
   */
  private readonly _startMode: string;

  /**
   * Set of group names that should inherit the default group's
   * patterns. A `set-mode` target is a FLAT MODE — its own patterns
   * take priority but unmatched input falls through to the default
   * patterns. `push` targets stay exclusive (F04 / XML semantics).
   */
  private readonly _inheritingModes: ReadonlySet<string>;

  /**
   * On-token callback — null means no callback (zero overhead).
   * When set, fires after each token match with a LexerContext.
   */
  private _onToken: OnTokenCallback | null = null;

  /**
   * Skip enabled flag — can be toggled by callbacks for groups
   * where whitespace is significant (e.g., CDATA, raw text).
   */
  private _skipEnabled: boolean = true;

  // -- Extension: Token lookbehind --

  /**
   * The most recently emitted token, for lookbehind in callbacks.
   * Updated after each token push (including callback-emitted tokens).
   * Reset to null on each tokenize() call.
   */
  private _lastEmittedToken: Token | null = null;

  // -- Extension: Bracket depth tracking --

  /**
   * Per-type bracket nesting depth counters.
   *
   * Tracks `()`, `[]`, and `{}` independently. Updated after each
   * token match in both standard and indentation modes. Exposed to
   * callbacks via `LexerContext.bracketDepth()`.
   *
   * This enables context-sensitive lexing for template literals,
   * string interpolation, and other constructs where bracket nesting
   * determines how to tokenize subsequent input.
   */
  private _bracketDepths = { paren: 0, bracket: 0, brace: 0 };

  /**
   * F10 regions: the open region frames, innermost last. Separate from the
   * group stack, so `set-mode`/`push`/`pop` inside a region never disturb
   * it. Capped at `MAX_REGION_FRAMES`.
   */
  private _regionFrames: RegionFrame[] = [];

  /**
   * The source text the last pattern match consumed, before any string
   * processing. Bracket depths are counted from this, never from the
   * token's value: a STRING token `"}"` has the value `}` once its quotes
   * are stripped, and counting that would move the depth (and so close a
   * region early) on text that is not a bracket at all.
   */
  private _lastLexeme: string = "";

  // -- Extension: Context keywords --

  /**
   * Pre-computed set of context-sensitive keywords for O(1) lookup.
   * Words in this set are emitted as NAME with TOKEN_CONTEXT_KEYWORD flag.
   */
  private readonly _contextKeywordSet: ReadonlySet<string>;

  /** Layout introducer keywords used when layout mode is active. */
  private readonly _layoutKeywordSet: ReadonlySet<string>;

  /** Pre-tokenize hooks: transform source text before lexing. */
  private _preTokenizeHooks: Array<(source: string) => string> = [];

  /** Post-tokenize hooks: transform token list after lexing. */
  private _postTokenizeHooks: Array<(tokens: Token[]) => Token[]> = [];

  /** Whether token/trivia source metadata should be preserved. */
  private readonly _preserveSourceInfo: boolean;

  /** Whether to record trivia for grammar token-adjacency predicates. */
  private readonly _preserveTokenGaps: boolean;

  /** Hard output bound checked before every token emission. */
  private readonly _maxTokens: number;

  /** Trivia collected since the previous emitted token. */
  private _pendingTrivia: Trivia[] = [];

  /** Gap before the next matched source token, even without full source info. */
  private _pendingGapFlags = 0;

  /** Sequential token index assigned in emission order. */
  private _nextTokenIndex: number = 0;

  /** F12: whether nextToken/snapshot/restore has applied the pre-tokenize hooks. */
  private _incrementalStarted: boolean = false;

  /** F12: whether tokenize() has run; the one-at-a-time API then refuses. */
  private _wholeStreamStarted: boolean = false;

  /** F12: tokens returned by nextToken so far, for the `maxTokens` cap. */
  private _incrementalCount: number = 0;

  /**
   * F12: a LEX_ERROR ended the stream. nextToken() then returns EOF,
   * without scanning, until restore() returns to an earlier state.
   */
  private _stoppedAtLexError: boolean = false;

  /**
   * F12: the snapshots this lexer issued. restore() accepts only these, so
   * a hand-built or copied snapshot (a NaN position, a negative token
   * count) can never hang the lexer or lift the `maxTokens` cap.
   */
  private readonly _issuedSnapshots = new WeakSet<LexerSnapshot>();
  /** Whether a parser has taken this lexer for its own (`claim()`). */
  private _claimed = false;

  constructor(source: string, grammar: TokenGrammar, options?: GrammarLexerOptions) {
    this._grammar = grammar;
    this._preserveSourceInfo = options?.preserveSourceInfo === true;
    this._preserveTokenGaps = options?.preserveTokenGaps === true;
    const maxTokens = options?.maxTokens ?? Number.POSITIVE_INFINITY;
    if (maxTokens !== Number.POSITIVE_INFINITY &&
        (!Number.isSafeInteger(maxTokens) || maxTokens < 1)) {
      throw new RangeError("GrammarLexer maxTokens must be a positive safe integer");
    }
    this._maxTokens = maxTokens;
    this._caseInsensitive = grammar.caseInsensitive === true;
    this._caseSensitive = grammar.caseSensitive !== false && !this._caseInsensitive;
    // Only lowercase the source for the legacy caseSensitive:false pattern-level mode.
    // For caseInsensitive keyword mode we keep the original source and normalize per-token
    // during keyword lookup, so non-keyword identifiers preserve their original casing.
    this._source =
      !this._caseSensitive && !this._caseInsensitive
        ? source.toLowerCase()
        : source;
    // When case-insensitive, store keywords in uppercase so lookups can use value.toUpperCase().
    this._keywordSet = new Set(
      this._caseInsensitive
        ? grammar.keywords.map((k) => k.toUpperCase())
        : grammar.keywords,
    );
    this._reservedSet = new Set(grammar.reservedKeywords ?? []);
    this._contextKeywordSet = new Set(grammar.contextKeywords ?? []);
    this._indentationMode = grammar.mode === "indentation";
    this._layoutMode = grammar.mode === "layout";
    this._layoutKeywordSet = new Set(grammar.layoutKeywords ?? []);
    this._hasSkipPatterns = (grammar.skipDefinitions ?? []).length > 0;

    // Build alias map: definition name -> alias name.
    // For example, STRING_DQ -> STRING. When we match STRING_DQ, we
    // emit the token type as STRING (the alias).
    this._aliasMap = {};
    for (const defn of grammar.definitions) {
      if (defn.alias) {
        this._aliasMap[defn.name] = defn.alias;
      }
    }

    // When case-insensitive mode is active, compile all regexes with the
    // "i" flag so that patterns written with lowercase character classes
    // (e.g. /[a-z]+/) also match uppercase input. This mirrors the Rust
    // lexer's approach of lowercasing the entire source, but preserves
    // original casing in token values.
    const reFlags = this._caseInsensitive ? "i" : "";

    // Compile token patterns into regex objects.
    // Order matters — patterns are tried in the order they appear in the
    // .tokens file. This is the "first match wins" rule from Lex/Flex.
    this._patterns = grammar.definitions.map((defn) => {
      const patternSource = defn.isRegex ? defn.pattern : escapeRegExp(defn.pattern);
      return {
        name: defn.name,
        pattern: compileGrammarRegExp(patternSource, reFlags),
        alias: defn.alias,
      };
    });

    // Compile skip patterns (comments, whitespace, etc.).
    // These are tried before token patterns at each position.
    this._skipPatterns = (grammar.skipDefinitions ?? []).map((defn) => {
      const patternSource = defn.isRegex ? defn.pattern : escapeRegExp(defn.pattern);
      return {
        name: defn.name,
        pattern: compileGrammarRegExp(patternSource, reFlags),
      };
    });

    // --- Pattern groups ---
    // Compile per-group patterns. The "default" group uses the top-level
    // definitions. Named groups use their own definitions. When no groups
    // are defined, _groupPatterns has only "default".
    this._groupPatterns = {
      default: [...this._patterns],
    };

    if (grammar.groups) {
      for (const [groupName, group] of Object.entries(grammar.groups)) {
        const compiled: CompiledPattern[] = group.definitions.map((defn) => {
          const patternSource = defn.isRegex ? defn.pattern : escapeRegExp(defn.pattern);
          // Register aliases from group definitions
          if (defn.alias) {
            this._aliasMap[defn.name] = defn.alias;
          }
          return {
            name: defn.name,
            pattern: compileGrammarRegExp(patternSource, reFlags),
            alias: defn.alias,
          };
        });
        this._groupPatterns[groupName] = compiled;
      }
    }

    // --- F10: declarative lexer mode transitions ---
    // A .tokens grammar may declare a transitions: table plus a
    // start_mode:. The matcher (try_match_token_in_group) selects
    // patterns by the active mode (top of _groupStack); we consult
    // this table after each emitted token (apply_transitions) to
    // switch the active mode -- enabling context-sensitive lexing
    // (regex-vs-division, template substitution) without a
    // host-language callback.
    this._transitions = grammar.transitions ?? [];

    // Resolve start_mode (default to "default" if unset or unknown).
    const startCandidate = grammar.startMode;
    this._startMode =
      startCandidate !== undefined &&
      (startCandidate === "default" ||
        Object.prototype.hasOwnProperty.call(this._groupPatterns, startCandidate))
        ? startCandidate
        : "default";

    // A group reached via set-mode is a FLAT MODE that inherits the
    // default group's patterns; one reached only by push is exclusive.
    // Compute the set of inheriting modes at construction time so the
    // pattern-match hot path is just a Set lookup.
    const pushTargets = new Set<string>();
    const setModeTargets = new Set<string>();
    for (const rule of this._transitions) {
      for (const action of rule.actions) {
        assertRegionAction(action, rule.lineNumber);
        if (action.target === undefined) continue;
        if (action.kind === "push") pushTargets.add(action.target);
        if (action.kind === "set_mode") setModeTargets.add(action.target);
      }
    }
    const inheriting = new Set<string>();
    for (const name of setModeTargets) {
      if (name !== "default" && !pushTargets.has(name)) inheriting.add(name);
    }
    this._inheritingModes = inheriting;

    // Initialize the group stack with the configured start mode (F10).
    this._groupStack = PersistentStack.of(this._startMode);
  }

  // -- Public API: callback registration --

  /**
   * Register a callback that fires on every token match.
   *
   * The callback receives the matched token and a `LexerContext`. It can
   * use the context to push/pop groups, emit extra tokens, suppress the
   * current token, or toggle skip processing.
   *
   * Only one callback can be registered at a time. Pass `null` to clear.
   *
   * The callback is NOT invoked for:
   * - Skip pattern matches (they produce no tokens)
   * - Tokens emitted via `ctx.emit()` (prevents infinite loops)
   * - The EOF token
   */
  setOnToken(callback: OnTokenCallback | null): void {
    this._onToken = callback;
  }

  // -- Public API: group introspection (used by LexerContext) --

  /** Check whether a group name is defined in the grammar. */
  hasGroup(groupName: string): boolean {
    return groupName in this._groupPatterns;
  }

  /** Return all available group names. */
  availableGroups(): string[] {
    return Object.keys(this._groupPatterns);
  }

  /** Return the name of the currently active group (top of stack). */
  activeGroup(): string {
    return this._groupStack.top;
  }

  /** Return the depth of the group stack (always >= 1). */
  groupStackDepth(): number {
    return this._groupStack.length;
  }

  // -- Extension: Bracket depth --

  /**
   * Return the current nesting depth for a specific bracket type,
   * or the total depth across all types if no argument is given.
   *
   * This is the public API used by LexerContext to expose bracket
   * depth to callbacks. Language packages use this for template
   * literal interpolation and similar nested constructs.
   */
  bracketDepth(kind?: "paren" | "bracket" | "brace"): number {
    if (kind === undefined) {
      return (
        this._bracketDepths.paren +
        this._bracketDepths.bracket +
        this._bracketDepths.brace
      );
    }
    return this._bracketDepths[kind];
  }

  // -- Hook registration --

  /**
   * Register a text transform to run before tokenization.
   *
   * The hook receives the raw source string and returns a (possibly
   * modified) source string. Multiple hooks compose left-to-right.
   */
  addPreTokenize(hook: (source: string) => string): void {
    this._preTokenizeHooks.push(hook);
  }

  /**
   * Register a token transform to run after tokenization.
   *
   * The hook receives the full token list (including EOF) and returns
   * a (possibly modified) token list. Multiple hooks compose left-to-right.
   */
  addPostTokenize(hook: (tokens: Token[]) => Token[]): void {
    this._postTokenizeHooks.push(hook);
  }

  // -- Main tokenization entry point --

  /**
   * Tokenize the source code using the grammar's token definitions.
   *
   * Dispatches to the appropriate tokenization method based on whether
   * indentation mode is active. Resets the group stack and skip flag
   * at the end so the lexer can be reused for multiple `tokenize()` calls.
   *
   * Pre-tokenize hooks transform the source text before lexing begins.
   * Post-tokenize hooks transform the token list after lexing completes.
   *
   * @returns A list of Token objects, always ending with an EOF token.
   * @throws LexerError if an unexpected character is encountered, a
   *         reserved keyword is used, or indentation is inconsistent.
   */
  tokenize(): Token[] {
    // One lexer, one way of lexing: tokenize() would apply the pre-tokenize
    // hooks a second time and lex from wherever nextToken() stopped.
    if (this._incrementalStarted) {
      throw new Error("tokenize: this lexer is already lexing one token at a time");
    }
    this._wholeStreamStarted = true;
    // Stage 1: Pre-tokenize hooks transform the source text.
    if (this._preTokenizeHooks.length > 0) {
      let source = this._source;
      for (const hook of this._preTokenizeHooks) {
        source = hook(source);
      }
      this._source = source;
    }

    // Reset extension state for reuse.
    this._lastEmittedToken = null;
    this._bracketDepths = { paren: 0, bracket: 0, brace: 0 };
    this._groupStack = PersistentStack.of(this._startMode);
    this._skipEnabled = true;
    this._regionFrames = [];
    this._pendingTrivia = [];
    this._pendingGapFlags = 0;
    this._nextTokenIndex = 0;

    // Stage 2: Core tokenization.
    let tokens: Token[];
    if (this._indentationMode) {
      tokens = this._tokenizeIndentation();
    } else if (this._layoutMode) {
      tokens = this._tokenizeLayout();
    } else {
      tokens = this._tokenizeStandard();
    }

    // Stage 3: Post-tokenize hooks transform the token list.
    for (const hook of this._postTokenizeHooks) {
      tokens = hook(tokens);
    }

    return tokens;
  }

  // -- F12: resumable, one-token-at-a-time lexing --
  //
  // `tokenize()` lexes the whole file before the parser starts, so a
  // wrong first guess about a context-dependent token (is `/` a regex or a
  // division?) is baked into the stream. F12 lets the parser correct it:
  // the parser's token source records a snapshot before each token, and
  // when the grammar expects a different reading it restores that snapshot
  // and lexes one token in another mode. The three pieces:
  //
  //   snapshot()          every bit of state the next token depends on
  //   restore(s)          go back to it
  //   nextToken(mode)     lex exactly one token; `mode`, if given, replaces
  //                       the active group for that token only
  //
  //   source   a / b / c
  //            ^ snapshot s, nextToken()          -> NAME a
  //              ^ snapshot t, nextToken()        -> REGEX "/ b /" (guess)
  //            restore(t), nextToken("div")       -> SLASH "/"
  //
  // A character that matches nothing does not throw here: it becomes a
  // LEX_ERROR token (one code point; a reserved word becomes one LEX_ERROR
  // for the whole word), because a wrong guess can run into text that only
  // lexes under the right reading. The parser fails on it only if it
  // actually needs that token. No grammar rule can consume a LEX_ERROR, so
  // a consumer must treat reaching one as fatal. Limits (`maxTokens`) still
  // throw: a cap is never deferred.
  //
  // A LEX_ERROR ends the stream. Every later call, in any mode, returns EOF
  // at the position just after the LEX_ERROR, without scanning, until a
  // restore() goes back to a state before it:
  //
  //   source   ' \ ' \ ' \ …
  //   tokens   LEX_ERROR "'"   EOF   EOF   EOF …
  //
  // Nothing after a LEX_ERROR is reachable without a restore (no rule can
  // consume it), so the lexer stops rather than guess on. Lexing on would
  // also be quadratic: in `'\'\'\…` every failed string attempt scans to
  // the end of the source before giving up, and each LEX_ERROR moves on by
  // only one character, so pulling to EOF would cost O(n²). The stopped
  // state is part of the snapshot: a snapshot taken after the error
  // restores it, one taken before clears it. An unknown `mode` still
  // throws first, stopped or not.
  //
  // Snapshots are O(1) in the nesting depth. The group stack is persistent
  // (`persistent-stack.ts`): a snapshot shares the lexer's current stack
  // node rather than copying the stack, so a parser that keeps one snapshot
  // per token at depth d costs O(tokens), not O(tokens × d). The other
  // fields are a few numbers, one token reference, and the trivia waiting
  // for the next token, which is empty between nextToken() calls (each
  // returned token takes it as its leading trivia).
  //
  // Supported for the standard lexer only. Indentation and layout modes,
  // on-token callbacks and post-tokenize hooks work on the whole stream,
  // so nextToken() refuses them rather than lex differently from tokenize().

  /**
   * Every piece of state the next token depends on (F12). Restoring it
   * and lexing again gives the same token, because lexing is deterministic.
   */
  snapshot(): LexerSnapshot {
    this._startIncremental();
    const state: LexerSnapshot = new FrozenLexerSnapshot({
      pos: this._pos,
      regionFrames: Object.freeze([...this._regionFrames]),
      line: this._line,
      column: this._column,
      skipEnabled: this._skipEnabled,
      lastEmittedToken: this._lastEmittedToken,
      bracketDepths: Object.freeze({ ...this._bracketDepths }),
      pendingTrivia: this._pendingTrivia.length === 0
        ? NO_TRIVIA
        : Object.freeze([...this._pendingTrivia]),
      pendingGapFlags: this._pendingGapFlags,
      nextTokenIndex: this._nextTokenIndex,
      emittedCount: this._incrementalCount,
      stoppedAtLexError: this._stoppedAtLexError,
    }, this._groupStack); // shared, not copied: no later push, pop or set-mode changes it
    this._issuedSnapshots.add(state);
    return state;
  }

  /**
   * Characters (UTF-16 code units) of the source consumed so far: where
   * the next token's leading trivia starts. Read-only. An F12 token source
   * charges each token it lexes by how far this moves, so re-reading a
   * token after a long comment costs what the lexer actually redid.
   */
  offset(): number {
    return this._pos;
  }

  /**
   * Mark the lexer as owned by one parser, for good (F12, #22384). Returns
   * true the first time it is called and false ever after, so a parser that
   * pulls tokens on demand can refuse a lexer another parser already pulls
   * from: two parsers driving one lexer would each move it under the other.
   * Claiming changes nothing else; `tokenize`, `nextToken`, `snapshot` and
   * `restore` work as before. (JavaScript runs one call at a time, so the
   * check and the set cannot interleave.)
   */
  claim(): boolean {
    if (this._claimed) return false;
    this._claimed = true;
    return true;
  }

  /**
   * Return to a state that `snapshot()` recorded on this lexer.
   *
   * @throws Error when `state` was not issued by this lexer's `snapshot()`:
   *   a copy, a hand-built object or another lexer's snapshot. Snapshots
   *   are frozen, so an issued one holds only values this lexer wrote.
   */
  restore(state: LexerSnapshot): void {
    this._startIncremental();
    if (!this._issuedSnapshots.has(state)) {
      throw new Error("restore: the snapshot was not issued by this lexer");
    }
    this._pos = state.pos;
    this._regionFrames = [...state.regionFrames];
    this._line = state.line;
    this._column = state.column;
    // Every issued snapshot is a FrozenLexerSnapshot; O(1), nothing copied.
    this._groupStack = FrozenLexerSnapshot.groupStackNode(state) as PersistentStack<string>;
    this._skipEnabled = state.skipEnabled;
    this._lastEmittedToken = state.lastEmittedToken;
    this._bracketDepths = { ...state.bracketDepths };
    this._pendingTrivia = [...state.pendingTrivia];
    this._pendingGapFlags = state.pendingGapFlags ?? 0;
    this._nextTokenIndex = state.nextTokenIndex;
    this._incrementalCount = state.emittedCount;
    this._stoppedAtLexError = state.stoppedAtLexError;
  }

  /**
   * Lex exactly one token and return it; at the end of the source, return
   * EOF (again on every later call).
   *
   * Text that matches nothing comes back as a LEX_ERROR token, and a
   * LEX_ERROR ends the stream: every later call, in any mode, returns EOF
   * at the position just after it, without scanning, until `restore()`.
   *
   * @param mode - A group to use for this token instead of the active one.
   *   The F10 transitions then run as usual, on the active group stack, so
   *   the override never leaks into the following tokens.
   * @throws Error when `mode` is not a group of this grammar, or when the
   *   lexer is configured for whole-stream processing (indentation or
   *   layout mode, an on-token callback, post-tokenize hooks).
   * @throws LexerError when `maxTokens` is exceeded.
   */
  nextToken(mode: string | null = null): Token {
    this._startIncremental();
    // An own property only: `"toString" in groups` is true for any object.
    if (mode !== null && !Object.prototype.hasOwnProperty.call(this._groupPatterns, mode)) {
      throw new Error(`nextToken: unknown lexer mode ${JSON.stringify(mode)}`);
    }
    const out: Token[] = [];
    // A LEX_ERROR ended the stream: EOF where it stopped, scanning nothing.
    // Without this, text such as `'\'\'\…` re-scans to the end of the
    // source at every quote, which makes pulling to EOF quadratic.
    if (this._stoppedAtLexError) {
      this._emitIncremental(out, this._eofToken());
      return out[0];
    }
    while (out.length === 0) {
      if (this._pos >= this._source.length) {
        this._emitIncremental(out, this._eofToken());
        break;
      }
      const char = this._source[this._pos];
      if (this._hasSkipPatterns) {
        if (this._skipEnabled && this._trySkip()) continue;
      } else if (char === " " || char === "\t" || char === "\r") {
        this._consumeDefaultWhitespace();
        continue;
      }
      if (char === "\n") {
        const newlineTok: Token = { type: "NEWLINE", value: "\\n", line: this._line, column: this._column };
        const startOffset = this._pos;
        this._advance();
        this._recordGap("\n");
        this._emitIncremental(out, this._withOptionalSourceInfo(newlineTok, startOffset));
        break;
      }
      const group = mode ?? this._groupStack.top;
      let token: Token | null;
      try {
        token = this._matchToken(group);
      } catch (error) {
        if (!(error instanceof LexerError)) throw error;
        // A reserved word: the whole word becomes one LEX_ERROR, so the
        // rest of it never reads as an identifier of its own.
        this._emitIncremental(out, this._lexErrorToken(this._firstMatchLength(group)));
        this._stoppedAtLexError = true;
        break;
      }
      if (token === null) {
        this._emitIncremental(out, this._lexErrorToken(0));
        this._stoppedAtLexError = true;
        break;
      }
      this._updateBracketDepth(this._lastLexeme);
      this._emitIncremental(out, token);
      this._applyTransitions(token);
    }
    return out[0];
  }

  /** Apply the pre-tokenize hooks once and refuse whole-stream features. */
  private _startIncremental(): void {
    if (this._indentationMode || this._layoutMode || this._onToken !== null ||
      this._postTokenizeHooks.length > 0) {
      throw new Error(
        "nextToken/restore support the standard lexer only: indentation and layout modes, " +
        "on-token callbacks and post-tokenize hooks need tokenize()",
      );
    }
    if (this._incrementalStarted) return;
    if (this._wholeStreamStarted) {
      throw new Error("nextToken/snapshot/restore: this lexer already ran tokenize()");
    }
    // All hooks or none: if one throws, nothing is marked as started and
    // the source is left as it was.
    let source = this._source;
    for (const hook of this._preTokenizeHooks) {
      source = hook(source);
    }
    this._source = source;
    this._incrementalStarted = true;
  }

  /** The EOF token at the current position (F12). */
  private _eofToken(): Token {
    const eof: Token = { type: "EOF", value: "", line: this._line, column: this._column };
    return this._withOptionalSourceInfo(eof, this._pos);
  }

  /**
   * Text that lexes as nothing, as a LEX_ERROR token: `length` code units,
   * or one whole code point when `length` is 0.
   */
  private _lexErrorToken(length: number): Token {
    const startOffset = this._pos;
    const value = length > 0
      ? this._source.slice(this._pos, this._pos + length)
      : String.fromCodePoint(this._source.codePointAt(this._pos) ?? 0);
    const token: Token = {
      type: LEX_ERROR,
      value,
      line: this._line,
      column: this._column,
    };
    for (let i = 0; i < token.value.length; i++) this._advance();
    return this._withOptionalSourceInfo(token, startOffset);
  }

  /** Length of the first non-empty match in `group` at the current position, or 0. */
  private _firstMatchLength(group: string): number {
    const region = this._regionPatterns() ?? [];
    for (const { pattern } of region.concat(this._patternsForGroup(group))) {
      pattern.lastIndex = this._pos;
      const match = pattern.exec(this._source);
      if (match !== null && match[0].length > 0) return match[0].length;
    }
    return 0;
  }

  /** `_emitToken` for one-at-a-time lexing: the cap counts every token. */
  private _emitIncremental(out: Token[], token: Token): void {
    if (this._incrementalCount >= this._maxTokens) {
      throw new LexerError(
        `Token count exceeds ${this._maxTokens}-token limit`,
        token.line,
        token.column,
      );
    }
    this._incrementalCount += 1;
    this._emitToken(out, token);
  }

  // -- Standard (non-indentation) tokenization --

  /**
   * Tokenize without indentation tracking.
   *
   * The algorithm:
   *
   * 1. While there are characters left:
   *    a. If skip patterns exist and skip is enabled, try them.
   *    b. If no skip patterns, use default whitespace skip.
   *    c. If the current character is a newline, emit NEWLINE.
   *    d. Try active group's token patterns (first match wins).
   *    e. If callback registered, invoke it and process actions.
   *    f. If nothing matches, raise LexerError.
   * 2. Append EOF.
   *
   * When pattern groups are active, the lexer uses `_groupStack.top`
   * to determine which set of patterns to try. When a callback is
   * registered via `setOnToken()`, it fires after each token match
   * and can push/pop groups, emit extra tokens, or suppress the
   * current token.
   */
  private _tokenizeStandard(): Token[] {
    const tokens: Token[] = [];

    while (this._pos < this._source.length) {
      const char = this._source[this._pos];

      // --- Skip patterns (grammar-defined) ---
      // When the grammar has skip patterns AND skip is enabled, they
      // take over whitespace handling. The callback can disable skip
      // processing for groups where whitespace is significant (CDATA).
      if (this._hasSkipPatterns) {
        if (this._skipEnabled && this._trySkip()) {
          continue;
        }
      } else {
        // --- Default whitespace skip ---
        // Without skip patterns, use the hardcoded behavior: skip
        // spaces, tabs, carriage returns silently.
        if (char === " " || char === "\t" || char === "\r") {
          this._consumeDefaultWhitespace();
          continue;
        }
      }

      // --- Newlines become NEWLINE tokens ---
      // Newlines are structural — they mark line boundaries.
      if (char === "\n") {
        const newlineTok: Token = {
          type: "NEWLINE",
          value: "\\n",
          line: this._line,
          column: this._column,
        };
        const startOffset = this._pos;
        this._advance();
        this._recordGap("\n");
        this._emitToken(tokens, this._withOptionalSourceInfo(newlineTok, startOffset));
        continue;
      }

      // --- Try active group's token patterns (first match wins) ---
      // The active group is the top of the group stack. When no
      // groups are defined, this is always "default" (the top-level
      // definitions), preserving backward compatibility.
      const activeGroupName = this._groupStack.top;
      const token = this._matchToken(activeGroupName);
      if (token !== null) {
        // Update bracket depth tracking.
        this._updateBracketDepth(this._lastLexeme);

        // --- Invoke on-token callback ---
        // The callback can push/pop groups, emit extra tokens,
        // suppress the current token, or toggle skip processing.
        // Emitted tokens do NOT re-trigger the callback.
        if (this._onToken !== null) {
          const ctx = new LexerContext(
            this,
            this._source,
            this._pos,
            this._lastEmittedToken,
            token.line,
          );
          this._onToken(token, ctx);

          // Apply suppression: if the callback suppressed this
          // token, don't add it to the output.
          if (!ctx._suppressed) {
            this._emitToken(tokens, token);
          }

          // A replacement occupies the source token's position. Suppression
          // without a replacement instead leaves that source text in the gap.
          const inheritedGap = ctx._suppressed ? (token.flags ?? 0) & TOKEN_GAP_FLAGS : 0;
          if (ctx._suppressed && ctx._emitted.length === 0) {
            this._pendingGapFlags |= inheritedGap;
            this._recordGap(this._lastLexeme);
          }
          for (const [index, emitted] of ctx._emitted.entries()) {
            this._emitToken(tokens, index === 0 && inheritedGap !== 0
              ? { ...emitted, flags: (emitted.flags ?? 0) | inheritedGap }
              : emitted);
          }

          // Apply group stack actions in order.
          for (const [action, groupName] of ctx._groupActions) {
            if (action === "push") {
              this._groupStack = this._groupStack.push(groupName);
            } else if (action === "pop") {
              // The floor (the start mode) is never popped.
              this._groupStack = this._groupStack.pop();
            }
          }

          // Apply skip toggle if the callback changed it.
          if (ctx._skipEnabled !== null) {
            this._skipEnabled = ctx._skipEnabled;
          }

          // F10: the declarative table is the default; a registered
          // callback's actions run first and the table acts on the
          // resulting state. No-op when the grammar has no transitions.
          this._applyTransitions(token);
        } else {
          this._emitToken(tokens, token);

          // F10: consult the declarative table so the new mode governs
          // the NEXT match. No-op when the grammar has no transitions.
          this._applyTransitions(token);
        }
        continue;
      }

      throw new LexerError(
        `Unexpected character: ${JSON.stringify(char)}`,
        this._line,
        this._column,
      );
    }

    // --- Append EOF sentinel ---
    const eof: Token = {
      type: "EOF",
      value: "",
      line: this._line,
      column: this._column,
    };
    this._emitToken(tokens, this._withOptionalSourceInfo(eof, this._pos));

    // Reset group stack and skip flag for reuse (in case tokenize is
    // called again on the same instance). F10: reset to the configured
    // start mode, not the bare "default".
    this._groupStack = PersistentStack.of(this._startMode);
    this._regionFrames = [];
    this._skipEnabled = true;

    return tokens;
  }

  // -- Extension: Bracket depth tracking helper --

  /**
   * Update bracket depth counters based on a token's value.
   *
   * Called after each token match in both standard and indentation modes.
   * Only single-character values are checked — multi-character tokens
   * cannot be brackets.
   */
  private _updateBracketDepth(value: string): void {
    if (value.length !== 1) return;
    switch (value) {
      case "(": this._bracketDepths.paren++; break;
      case ")": if (this._bracketDepths.paren > 0) this._bracketDepths.paren--; break;
      case "[": this._bracketDepths.bracket++; break;
      case "]": if (this._bracketDepths.bracket > 0) this._bracketDepths.bracket--; break;
      case "{": this._bracketDepths.brace++; break;
      case "}": if (this._bracketDepths.brace > 0) this._bracketDepths.brace--; break;
    }
  }

  // -- F10: declarative lexer mode transitions --

  /**
   * The grammar token name used to match a token against transition
   * rules. The Token.type discriminator already matches the .tokens
   * token name (e.g. "NAME", "NUMBER", "KEYWORD"), so a token's type
   * IS its transition key.
   */
  private _transitionKey(token: Token): string {
    return token.type;
  }

  /**
   * Apply the declarative mode-transition table after a token is
   * emitted. The first rule whose trigger token-name, optional `in MODE`
   * guard, and optional `KEYWORD="value"` guard all match wins; its
   * actions mutate the active-mode register (top of `_groupStack`)
   * and/or the skip flag:
   *
   *   set_mode      -- replace the active mode in place (flat toggle)
   *   push / pop    -- F04 nested-region save / restore
   *   enable_skip /
   *   disable_skip  -- toggle skip processing
   *
   * No-op when the table is empty (behavior identical to F04).
   */
  private _applyTransitions(token: Token): void {
    if (this._transitions.length === 0) return;

    const key = this._transitionKey(token);
    const active = this._groupStack.top;

    let matchedActions: readonly TransitionAction[] | null = null;
    for (const rule of this._transitions) {
      if (!rule.onTokens.includes(key)) continue;
      if (rule.inMode !== undefined && rule.inMode !== active) continue;
      if (rule.onValue !== undefined && rule.onValue !== token.value) continue;

      matchedActions = rule.actions;
      break;
    }
    if (matchedActions === null) return;

    for (const action of matchedActions) {
      switch (action.kind) {
        case "set_mode":
          if (action.target !== undefined) {
            this._groupStack = this._groupStack.withTop(action.target);
          }
          break;
        case "push":
          if (action.target !== undefined) {
            this._groupStack = this._groupStack.push(action.target);
          }
          break;
        case "pop":
          // The floor (the start mode) is never popped.
          this._groupStack = this._groupStack.pop();
          break;
        case "enable_skip":
          this._skipEnabled = true;
          break;
        case "disable_skip":
          this._skipEnabled = false;
          break;
        case "open_region":
          this._openRegion(action, token);
          break;
        case "close_region":
          // A close with nothing open is a no-op, like `pop` at the bottom.
          this._regionFrames.pop();
          break;
      }
    }
  }

  /**
   * Push a region frame for `open-region GROUP on KIND` (F10 regions).
   *
   * Runs after the triggering token's brackets were counted, so the frame
   * remembers the depth at which the region's closer must appear. Fails
   * closed past `MAX_REGION_FRAMES`: deeply nested templates are a lexer
   * error, never unbounded memory.
   */
  private _openRegion(action: TransitionAction, token: Token): void {
    // The constructor refused any open_region without both (assertRegionAction).
    if (action.target === undefined || action.bracket === undefined) return;
    if (this._regionFrames.length >= MAX_REGION_FRAMES) {
      throw new LexerError(
        `Too many nested regions (more than ${MAX_REGION_FRAMES})`,
        token.line,
        token.column,
      );
    }
    this._regionFrames.push(Object.freeze({
      group: action.target,
      kind: action.bracket,
      depth: this._bracketDepths[action.bracket],
    }));
  }

  /**
   * The innermost region's patterns when the lexer is at that region's own
   * depth, else null (F10 regions).
   *
   * Exclusive: only the group's own patterns, never the default
   * fall-through, so a region group's closer cannot be shadowed by an
   * ordinary token and an ordinary token is never read by the region.
   * A frame naming a group this grammar lacks has no patterns.
   */
  private _regionPatterns(): CompiledPattern[] | null {
    const frame = this._regionFrames[this._regionFrames.length - 1];
    if (frame === undefined || this._bracketDepths[frame.kind] !== frame.depth) return null;
    return Object.prototype.hasOwnProperty.call(this._groupPatterns, frame.group)
      ? this._groupPatterns[frame.group]
      : null;
  }

  /**
   * Match the next token: the innermost region first, at its own depth,
   * then `groupName` as usual (F10 regions). With no region open this is
   * exactly `_tryMatchTokenInGroup(groupName)`.
   */
  private _matchToken(groupName: string): Token | null {
    for (let region = this._regionPatterns(); region !== null; region = this._regionPatterns()) {
      const token = this._tryMatchPatterns(region);
      if (token !== null) return token;
      if (!this._leaveUnclosedRegions()) break;
    }
    return this._tryMatchTokenInGroup(groupName);
  }

  /**
   * After the innermost region's patterns failed at its own depth: pop the
   * regions that the closing bracket here leaves (F10 regions).
   *
   * If the next character is a closing bracket of the frame's kind, and
   * the region group could not read it as its closer, that bracket closes
   * the level which contained the region. The region can then never be
   * closed: in ECMAScript, `` `${ } `` with no `` }...` `` after it. The
   * frame is popped, along with each frame of the same kind and depth
   * beneath it. Whatever then reads the bracket (a single-character
   * RBRACE, a longer token such as `}}`, a LEX_ERROR, or a parser-chosen
   * mode) makes no difference.
   *
   * This is what keeps lexing linear. Left open, the frame would make
   * every later `}` retry the region's closers, and a template tail scans
   * to the end of the input looking for its backtick:
   *
   * ```
   *   `${ } } } } ...      n closing braces
   *   without this rule:   n scans of O(n) each   -> O(n^2)
   *   with it:             one scan, frame popped -> O(n)
   * ```
   *
   * Each failed scan at a closer pops at least one frame, so a frame costs
   * at most one failed scan.
   *
   * @returns true when frames were popped (the caller then looks at the new
   *   innermost frame), false when the next character is no closer of the
   *   frame's kind.
   */
  private _leaveUnclosedRegions(): boolean {
    const top = this._regionFrames[this._regionFrames.length - 1];
    if (top === undefined || this._source[this._pos] !== CLOSING_BRACKET[top.kind]) return false;
    for (;;) {
      const frame = this._regionFrames[this._regionFrames.length - 1];
      if (frame === undefined || frame.kind !== top.kind || frame.depth !== top.depth) return true;
      this._regionFrames.pop();
    }
  }

  // -- Indentation mode tokenization --

  /**
   * Tokenize with Python-style indentation tracking.
   *
   * This method implements the full indentation algorithm: it maintains
   * an indent stack, tracks bracket depth for implicit line joining,
   * and emits synthetic INDENT/DEDENT/NEWLINE tokens.
   */
  private _tokenizeIndentation(): Token[] {
    const tokens: Token[] = [];
    const indentStack: number[] = [0];
    let bracketDepth = 0;
    let atLogicalLineStart = true;

    while (this._pos < this._source.length) {
      // Process line start (indentation)
      if (atLogicalLineStart) {
        const result = this._processLineStart(indentStack);
        if (result === "skip") {
          continue;
        }
        for (const token of result) {
          this._emitToken(tokens, token);
        }
        atLogicalLineStart = false;
        if (this._pos >= this._source.length) {
          break;
        }
      }

      const char = this._source[this._pos];

      // Newline handling
      if (char === "\n") {
        this._recordGap("\n");
        // A break inside brackets joins the physical lines. A closer later
        // on the continuation line must not reopen indentation processing.
        atLogicalLineStart = bracketDepth === 0;
        if (atLogicalLineStart) {
          const newlineTok: Token = {
            type: "NEWLINE",
            value: "\\n",
            line: this._line,
            column: this._column,
          };
          const startOffset = this._pos;
          this._advance();
          this._emitToken(tokens, this._withOptionalSourceInfo(newlineTok, startOffset));
        } else {
          this._advance();
        }
        continue;
      }

      // Inside brackets: skip whitespace
      if (
        bracketDepth > 0 &&
        (char === " " || char === "\t" || char === "\r")
      ) {
        this._consumeDefaultWhitespace();
        continue;
      }

      // Try skip patterns
      if (this._trySkip()) {
        continue;
      }

      // Try token patterns (always uses default group for indentation mode)
      const tok = this._matchToken("default");
      if (tok !== null) {
        // Track bracket depth (local for INDENT/DEDENT logic)
        // Raw text, not the token's value: see `_lastLexeme`.
        const lexeme = this._lastLexeme;
        if (lexeme === "(" || lexeme === "[" || lexeme === "{") {
          bracketDepth++;
        } else if (
          lexeme === ")" ||
          lexeme === "]" ||
          lexeme === "}"
        ) {
          bracketDepth--;
        }
        // Track bracket depth (shared for callback access)
        this._updateBracketDepth(lexeme);
        this._emitToken(tokens, tok);

        // F10: apply declarative mode transitions. No-op when empty.
        this._applyTransitions(tok);
        continue;
      }

      throw new LexerError(
        `Unexpected character: ${JSON.stringify(char)}`,
        this._line,
        this._column,
      );
    }

    // Terminate the final statement before closing its enclosing blocks.
    // A physical NEWLINE already emitted at this boundary counts too.
    if (
      tokens.length === 0 ||
      tokens[tokens.length - 1].type !== "NEWLINE"
    ) {
      this._emitToken(tokens, this._withOptionalSourceInfo({
        type: "NEWLINE",
        value: "\\n",
        line: this._line,
        column: this._column,
      }, this._pos));
    }

    // EOF: emit remaining DEDENTs.
    while (indentStack.length > 1) {
      indentStack.pop();
      this._emitToken(tokens, this._withOptionalSourceInfo({
        type: "DEDENT",
        value: "",
        line: this._line,
        column: this._column,
      }, this._pos));
    }

    this._emitToken(tokens, this._withOptionalSourceInfo({
      type: "EOF",
      value: "",
      line: this._line,
      column: this._column,
    }, this._pos));

    // Reset group stack for reuse. F10: configured start mode.
    this._groupStack = PersistentStack.of(this._startMode);
    this._regionFrames = [];
    this._skipEnabled = true;

    return tokens;
  }

  private _tokenizeLayout(): Token[] {
    return this._applyLayout(this._tokenizeStandard());
  }

  private _applyLayout(tokens: Token[]): Token[] {
    const result: Token[] = [];
    const layoutStack: number[] = [];
    let pendingLayouts = 0;
    let suppressDepth = 0;

    for (let index = 0; index < tokens.length; index++) {
      const token = tokens[index];
      const typeName = token.typeName ?? token.type;

      if (typeName === "NEWLINE") {
        result.push(token);
        const nextToken = this._nextLayoutToken(tokens, index + 1);
        if (suppressDepth === 0 && nextToken !== null) {
          while (layoutStack.length > 0 && nextToken.column < layoutStack[layoutStack.length - 1]) {
            result.push(this._virtualLayoutToken("VIRTUAL_RBRACE", "}", nextToken));
            layoutStack.pop();
          }

          if (
            layoutStack.length > 0 &&
            (nextToken.typeName ?? nextToken.type) !== "EOF" &&
            nextToken.value !== "}" &&
            nextToken.column === layoutStack[layoutStack.length - 1]
          ) {
            result.push(this._virtualLayoutToken("VIRTUAL_SEMICOLON", ";", nextToken));
          }
        }
        continue;
      }

      if (typeName === "EOF") {
        while (layoutStack.length > 0) {
          result.push(this._virtualLayoutToken("VIRTUAL_RBRACE", "}", token));
          layoutStack.pop();
        }
        result.push(token);
        continue;
      }

      if (pendingLayouts > 0) {
        if (token.value === "{") {
          pendingLayouts -= 1;
        } else {
          for (let count = 0; count < pendingLayouts; count++) {
            layoutStack.push(token.column);
            result.push(this._virtualLayoutToken("VIRTUAL_LBRACE", "{", token));
          }
          pendingLayouts = 0;
        }
      }

      result.push(token);

      if (!this._isVirtualLayoutToken(token)) {
        if (token.value === "(" || token.value === "[" || token.value === "{") {
          suppressDepth += 1;
        } else if ((token.value === ")" || token.value === "]" || token.value === "}") && suppressDepth > 0) {
          suppressDepth -= 1;
        }
      }

      if (this._isLayoutKeyword(token)) {
        pendingLayouts += 1;
      }
    }

    return result;
  }

  private _nextLayoutToken(tokens: Token[], startIndex: number): Token | null {
    for (let index = startIndex; index < tokens.length; index++) {
      const token = tokens[index];
      if ((token.typeName ?? token.type) !== "NEWLINE") {
        return token;
      }
    }
    return null;
  }

  private _virtualLayoutToken(typeName: string, value: string, anchor: Token): Token {
    return this._withOptionalSourceInfo({
      type: typeName,
      typeName,
      value,
      line: anchor.line,
      column: anchor.column,
    }, anchor.startOffset ?? this._pos);
  }

  private _isVirtualLayoutToken(token: Token): boolean {
    return (token.typeName ?? token.type).startsWith("VIRTUAL_");
  }

  private _isLayoutKeyword(token: Token): boolean {
    if (this._layoutKeywordSet.size === 0) {
      return false;
    }
    const value = token.value ?? "";
    return this._layoutKeywordSet.has(value) || this._layoutKeywordSet.has(value.toLowerCase());
  }

  /**
   * Process indentation at the start of a logical line.
   *
   * Returns "skip" if the line should be skipped (blank/comment),
   * or an array of INDENT/DEDENT tokens.
   */
  private _processLineStart(indentStack: number[]): "skip" | Token[] {
    let indent = 0;
    const indentStartLine = this._line;
    const indentStartColumn = this._column;
    const indentStartOffset = this._pos;
    while (this._pos < this._source.length) {
      const char = this._source[this._pos];
      if (char === " ") {
        indent++;
        this._advance();
      } else if (char === "\t") {
        throw new LexerError(
          "Tab character in indentation (use spaces only)",
          this._line,
          this._column,
        );
      } else {
        break;
      }
    }

    if (indent > 0) {
      this._pushTrivia(
        "WHITESPACE",
        this._source.slice(indentStartOffset, this._pos),
        indentStartLine,
        indentStartColumn,
        indentStartOffset,
      );
    }

    // Blank line or EOF
    if (this._pos >= this._source.length) {
      return "skip";
    }
    if (this._source[this._pos] === "\n") {
      const newlineStartLine = this._line;
      const newlineStartColumn = this._column;
      const newlineStartOffset = this._pos;
      this._advance(); // Consume newline to avoid infinite loop
      this._pushTrivia(
        "NEWLINE",
        "\n",
        newlineStartLine,
        newlineStartColumn,
        newlineStartOffset,
      );
      return "skip";
    }

    // Comment-only line — check skip patterns
    for (const pat of this._skipPatterns) {
      pat.pattern.lastIndex = this._pos;
      const match = pat.pattern.exec(this._source);
      if (match !== null) {
        const peekPos = this._pos + match[0].length;
        if (
          peekPos >= this._source.length ||
          this._source[peekPos] === "\n"
        ) {
          const triviaStartLine = this._line;
          const triviaStartColumn = this._column;
          const triviaStartOffset = this._pos;
          for (let i = 0; i < match[0].length; i++) {
            this._advance();
          }
          this._pushTrivia(
            pat.name,
            match[0],
            triviaStartLine,
            triviaStartColumn,
            triviaStartOffset,
          );
          if (
            this._pos < this._source.length &&
            this._source[this._pos] === "\n"
          ) {
            const newlineStartLine = this._line;
            const newlineStartColumn = this._column;
            const newlineStartOffset = this._pos;
            this._advance();
            this._pushTrivia(
              "NEWLINE",
              "\n",
              newlineStartLine,
              newlineStartColumn,
              newlineStartOffset,
            );
          }
          return "skip";
        }
      }
    }

    // Compare indent to current level
    const currentIndent = indentStack[indentStack.length - 1];
    const indentTokens: Token[] = [];

    if (indent > currentIndent) {
      indentStack.push(indent);
      indentTokens.push(this._withOptionalSourceInfo({
        type: "INDENT",
        value: "",
        line: this._line,
        column: 1,
      }, this._pos));
    } else if (indent < currentIndent) {
      while (
        indentStack.length > 1 &&
        indentStack[indentStack.length - 1] > indent
      ) {
        indentStack.pop();
        indentTokens.push(this._withOptionalSourceInfo({
          type: "DEDENT",
          value: "",
          line: this._line,
          column: 1,
        }, this._pos));
      }
      if (indentStack[indentStack.length - 1] !== indent) {
        throw new LexerError(
          "Inconsistent dedent",
          this._line,
          this._column,
        );
      }
    }

    return indentTokens;
  }

  // -- Shared helpers --

  /**
   * Try to match and consume a skip pattern at the current position.
   *
   * Skip patterns are defined in the `skip:` section of a .tokens file.
   * They match text that should be consumed without emitting a token —
   * typically comments and inline whitespace.
   *
   * @returns true if a skip pattern matched (text was consumed), false otherwise.
   */
  private _trySkip(): boolean {
    for (const pat of this._skipPatterns) {
      pat.pattern.lastIndex = this._pos;
      const match = pat.pattern.exec(this._source);
      // A skip pattern that matches the empty string (say `[ \t]*`) would
      // "skip" nothing forever; treat an empty match as no match.
      if (match !== null && match[0].length > 0) {
        const startLine = this._line;
        const startColumn = this._column;
        const startOffset = this._pos;
        for (let i = 0; i < match[0].length; i++) {
          this._advance();
        }
        this._pushTrivia(pat.name, match[0], startLine, startColumn, startOffset);
        return true;
      }
    }
    return false;
  }

  /** The patterns a group tries, in priority order. */
  private _patternsForGroup(groupName: string): CompiledPattern[] {
    // F10: a flat mode (a set-mode target) inherits the default group's
    // patterns. Its own patterns take priority (tried first); the rest
    // fall through by appending the default patterns. Nested push regions
    // are NOT in _inheritingModes and so stay exclusive (F04 / XML
    // semantics).
    //
    // Use `hasOwnProperty` (not bare bracket access) so that a grammar
    // whose `transitions:` table set a target like `"toString"` or
    // `"__proto__"` cannot reach an inherited prototype value — the
    // lookup must miss and fall back to the default patterns.
    let patterns = Object.prototype.hasOwnProperty.call(this._groupPatterns, groupName)
      ? this._groupPatterns[groupName]
      : this._patterns;
    if (groupName !== "default" && this._inheritingModes.has(groupName)) {
      const defaults = Object.prototype.hasOwnProperty.call(this._groupPatterns, "default")
        ? this._groupPatterns["default"]
        : this._patterns;
      patterns = patterns.concat(defaults);
    }
    return patterns;
  }

  /**
   * Try to match a token pattern from a specific group.
   *
   * Tries each compiled pattern in the named group in priority order
   * (first match wins). Handles keyword detection, reserved word
   * checking, aliases, and string escape processing.
   *
   * @param groupName - The pattern group to use (e.g., "default", "tag").
   * @returns A Token if a pattern matched, null otherwise.
   */
  private _tryMatchTokenInGroup(groupName: string): Token | null {
    return this._tryMatchPatterns(this._patternsForGroup(groupName));
  }

  /** Try `patterns` in order at the current position; first match wins. */
  private _tryMatchPatterns(patterns: readonly CompiledPattern[]): Token | null {
    for (const { name, pattern, alias } of patterns) {
      pattern.lastIndex = this._pos;
      const match = pattern.exec(this._source);
      if (match !== null) {
        let value = match[0];
        this._lastLexeme = match[0];
        const startLine = this._line;
        const startColumn = this._column;
        const startOffset = this._pos;

        // For case-insensitive grammars, normalize NAME tokens to uppercase for
        // keyword lookup. Keywords are stored uppercase in _keywordSet.
        const lookupValue = this._caseInsensitive ? value.toUpperCase() : value;

        const tokenType = resolveTokenType(
          name,
          lookupValue,
          this._keywordSet,
          this._reservedSet,
          alias,
          startLine,
          startColumn,
        );

        // Keyword tokens are emitted with their normalized (uppercase) value so
        // that `select`, `SELECT`, and `Select` all produce KEYWORD("SELECT").
        // Non-keyword identifiers always keep their original casing.
        if (this._caseInsensitive && tokenType === "KEYWORD") {
          value = lookupValue;
        }

        // Handle STRING tokens: strip quotes and optionally process escapes.
        // When escapeMode is "none", the lexer strips quotes but leaves escape
        // sequences as raw text.
        const effectiveName = this._aliasMap[name] ?? name;
        if (
          effectiveName === "STRING" ||
          name === "STRING" ||
          name.includes("STRING") ||
          (alias && alias.includes("STRING"))
        ) {
          // Multi-line strings use triple quotes, single-line use single quotes.
          if (
            value.length >= 6 &&
            (value.startsWith('"""') || value.startsWith("'''"))
          ) {
            const inner = value.slice(3, -3);
            value =
              this._grammar.escapeMode === "none"
                ? inner
                : processEscapes(inner);
          } else if (
            value.length >= 2 &&
            (value[0] === '"' || value[0] === "'")
          ) {
            const inner = value.slice(1, -1);
            value =
              this._grammar.escapeMode === "none"
                ? inner
                : processEscapes(inner);
          }
        }

        // Check if this NAME token is a context keyword — a word that
        // is sometimes a keyword and sometimes an identifier depending
        // on syntactic position. Context keywords are emitted as NAME
        // with the TOKEN_CONTEXT_KEYWORD flag, leaving the final
        // decision to the language-specific parser or callback.
        let flags = this._pendingGapFlags;
        this._pendingGapFlags = 0;
        if (
          tokenType === "NAME" &&
          this._contextKeywordSet.size > 0 &&
          this._contextKeywordSet.has(value)
        ) {
          flags |= TOKEN_CONTEXT_KEYWORD;
        }

        const tok: Token = flags !== 0
          ? { type: tokenType, value, line: startLine, column: startColumn, flags }
          : { type: tokenType, value, line: startLine, column: startColumn };

        for (let i = 0; i < match[0].length; i++) {
          this._advance();
        }

        return this._withOptionalSourceInfo(tok, startOffset);
      }
    }
    return null;
  }

  private _consumeDefaultWhitespace(): void {
    const startLine = this._line;
    const startColumn = this._column;
    const startOffset = this._pos;
    while (this._pos < this._source.length) {
      const char = this._source[this._pos];
      if (char !== " " && char !== "\t" && char !== "\r") {
        break;
      }
      this._advance();
    }
    if (this._pos > startOffset) {
      this._pushTrivia(
        "WHITESPACE",
        this._source.slice(startOffset, this._pos),
        startLine,
        startColumn,
        startOffset,
      );
    }
  }

  private _pushTrivia(
    type: string,
    value: string,
    line: number,
    column: number,
    startOffset: number,
  ): void {
    this._recordGap(value);
    if (!this._preserveSourceInfo) {
      return;
    }
    this._pendingTrivia.push({
      type,
      value,
      line,
      column,
      endLine: this._line,
      endColumn: this._column,
      startOffset,
      endOffset: this._pos,
    });
  }

  private _recordGap(text: string): void {
    if (!this._preserveTokenGaps || text.length === 0) return;
    this._pendingGapFlags |= TOKEN_PRECEDED_BY_SPACE;
    if (/[\r\n\u2028\u2029]/.test(text)) this._pendingGapFlags |= TOKEN_PRECEDED_BY_NEWLINE;
  }

  private _withOptionalSourceInfo(token: Token, startOffset: number): Token {
    if (!this._preserveSourceInfo) {
      return token;
    }
    return {
      ...token,
      startOffset,
      endOffset: this._pos,
      endLine: this._line,
      endColumn: this._column,
    };
  }

  private _emitToken(tokens: Token[], token: Token): void {
    if (tokens.length >= this._maxTokens) {
      throw new LexerError(
        `Token count exceeds ${this._maxTokens}-token limit`,
        token.line,
        token.column,
      );
    }
    let finalized = token;
    if (this._preserveSourceInfo) {
      finalized = {
        ...token,
        tokenIndex: this._nextTokenIndex++,
        ...(this._pendingTrivia.length > 0
          ? { leadingTrivia: [...this._pendingTrivia] }
          : {}),
      };
      this._pendingTrivia = [];
    }
    tokens.push(finalized);
    this._lastEmittedToken = finalized;
  }

  /**
   * Move position forward by one character, tracking line and column.
   *
   * When we encounter a newline character, we increment the line counter
   * and reset the column to 1. For all other characters, we just increment
   * the column.
   */
  private _advance(): void {
    if (this._pos < this._source.length) {
      if (this._source[this._pos] === "\n") {
        this._line += 1;
        this._column = 1;
      } else {
        this._column += 1;
      }
      this._pos += 1;
    }
  }
}

// ---------------------------------------------------------------------------
// Convenience function — backward-compatible wrapper
// ---------------------------------------------------------------------------

/**
 * Tokenize source code using a grammar (parsed from a `.tokens` file).
 *
 * This is a convenience wrapper around `GrammarLexer` that provides
 * backward compatibility with the original function-based API. It creates
 * a `GrammarLexer` instance and calls `tokenize()` on it.
 *
 * For advanced features like pattern groups and on-token callbacks, use
 * the `GrammarLexer` class directly.
 *
 * @param source - The raw source code text to tokenize.
 * @param grammar - A TokenGrammar object (parsed from a .tokens file).
 * @returns A list of Token objects, always ending with an EOF token.
 */
export function grammarTokenize(
  source: string,
  grammar: TokenGrammar,
  options?: GrammarLexerOptions,
): Token[] {
  return new GrammarLexer(source, grammar, options).tokenize();
}
