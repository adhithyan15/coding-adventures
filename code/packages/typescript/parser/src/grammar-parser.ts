/**
 * Grammar-Driven Parser — Parsing from .grammar Files
 * ======================================================
 *
 * Instead of hardcoding grammar rules as TypeScript methods (one method per rule),
 * this parser reads grammar rules from a .grammar file and interprets them
 * at runtime. The same TypeScript code can parse Python, Ruby, or any language —
 * just swap the .grammar file.
 *
 * =============================================================================
 * EXTENSIONS FOR STARLARK-LIKE LANGUAGES
 * =============================================================================
 *
 * This parser supports several extensions beyond basic EBNF interpretation:
 *
 * - **Packrat memoization**: Caches parse results for each (rule, position) pair,
 *   avoiding exponential backtracking. Essential for grammars with ~40 rules.
 *
 * - **Significant newlines**: If the grammar references NEWLINE tokens, they are
 *   treated as significant (not auto-skipped). Otherwise, NEWLINEs are transparent.
 *
 * - **Furthest failure tracking**: When parsing fails, the error message reports
 *   what was expected at the furthest position reached, not just the first failure.
 *
 * =============================================================================
 * HOW IT WORKS
 * =============================================================================
 *
 * The ``GrammarParser`` receives two inputs:
 *
 * 1. A ``ParserGrammar`` — parsed from a ``.grammar`` file.
 * 2. A list of ``Token`` objects — the output of the lexer.
 *
 * The parser walks the grammar rule tree, trying to match each element against
 * the token stream. Each EBNF element type has a natural interpretation:
 *
 * - **RuleReference** (lowercase): Recursively parse that grammar rule.
 * - **TokenReference** (uppercase): Match a token of that type.
 * - **Sequence** (``A B C``): Match A, then B, then C — all must succeed.
 * - **Alternation** (``A | B | C``): Try A; if fail, backtrack and try B.
 * - **Repetition** (``{ A }``): Match zero or more times.
 * - **Optional** (``[ A ]``): Match zero or one time.
 * - **Literal** (``"++"``): Match a token whose text value is that string.
 * - **Group** (``( A )``): Just a parenthesized sub-expression.
 */

import {
  LEX_ERROR,
  TOKEN_PRECEDED_BY_NEWLINE,
  TOKEN_PRECEDED_BY_SPACE,
  type Token,
  type Trivia,
} from "@coding-adventures/lexer";
import type {
  AdjacencyPredicate,
  GrammarElement,
  GrammarRule,
  ParserGrammar,
} from "@coding-adventures/grammar-tools";

import { PackratMemo } from "./packrat-memo.js";
import {
  LexerTokenSource,
  type RelexUndo,
  type ResumableLexer,
  type TokenSource,
} from "./token-source.js";

/**
 * Hold a grammar built in code to the caps a `relex:` section is parsed
 * under (grammar-tools' MAX_RELEX_RULES, MAX_RELEX_FROM and
 * MAX_RELEX_PAIRS), so the parser's relex tables stay as small as a
 * `.grammar` file allows (#22384). Checked before the grammar is used, and
 * before the lexer is claimed.
 */
//
// The caps are grammar-tools' values, repeated here rather than imported:
// this package imports grammar-tools for types only, so consumers that never
// build grammar-tools keep working. A test pins them to grammar-tools' own.
export const RELEX_MAX_RULES = 4096;
export const RELEX_MAX_FROM = 64;
export const RELEX_MAX_PAIRS = 4096;

/**
 * Token sources already driving a parser. A source holds one parse's
 * overrides, buffer and lexer position, so a second parser on it would
 * start from wherever the first one stopped (#22384). Held weakly: an
 * entry goes when its source does.
 */
const attachedSources = new WeakSet<TokenSource>();

function checkRelexSize(grammar: ParserGrammar): void {
  const rules = grammar.relex ?? [];
  if (rules.length > RELEX_MAX_RULES) {
    throw new GrammarParseError(`Too many relex rules: ${rules.length} (max ${RELEX_MAX_RULES})`);
  }
  let pairs = 0;
  for (const rule of rules) {
    if (rule.from.length > RELEX_MAX_FROM) {
      throw new GrammarParseError(
        `Relex rule (line ${rule.lineNumber}) has ${rule.from.length} sources (max ${RELEX_MAX_FROM})`,
      );
    }
    pairs += rule.from.length;
  }
  if (pairs > RELEX_MAX_PAIRS) {
    throw new GrammarParseError(`Too many relex (target, from) pairs: ${pairs} (max ${RELEX_MAX_PAIRS})`);
  }
}

type TraceHost = typeof globalThis & {
  process?: {
    stderr?: {
      write?: (message: string) => unknown;
    };
  };
};

/** Write parser traces without requiring Node globals in browser consumers. */
function writeTrace(message: string): void {
  const stderr = (globalThis as TraceHost).process?.stderr;
  if (typeof stderr?.write === "function") {
    stderr.write(message);
    return;
  }
  console.error(message.replace(/\n$/, ""));
}

// =============================================================================
// GENERIC AST NODES
// =============================================================================

/**
 * A generic AST node produced by grammar-driven parsing.
 */
export interface ASTNode {
  readonly ruleName: string;
  readonly children: ReadonlyArray<ASTNode | Token>;
  readonly startLine?: number;
  readonly startColumn?: number;
  readonly endLine?: number;
  readonly endColumn?: number;
  readonly startOffset?: number;
  readonly endOffset?: number;
  readonly firstTokenIndex?: number;
  readonly lastTokenIndex?: number;
  readonly leadingTrivia?: readonly Trivia[];
}

/**
 * Check if a child element is an ASTNode (not a Token).
 */
export function isASTNode(child: ASTNode | Token): child is ASTNode {
  return "ruleName" in child;
}

/**
 * Check if an ASTNode is a leaf node (wraps a single token).
 */
export function isLeafNode(node: ASTNode): boolean {
  return node.children.length === 1 && !isASTNode(node.children[0]);
}

/**
 * Get the token from a leaf node, or null for non-leaf nodes.
 */
export function getLeafToken(node: ASTNode): Token | null {
  if (isLeafNode(node) && !isASTNode(node.children[0])) {
    return node.children[0] as Token;
  }
  return null;
}

// =============================================================================
// PARSE ERROR
// =============================================================================

export class GrammarParseError extends Error {
  public readonly token: Token | null;

  /**
   * True when the parse was refused because the input nests deeper than the
   * parser's rule-depth limit (see `DEFAULT_MAX_RULE_DEPTH`), rather than
   * because the input does not match the grammar. Callers that sort errors
   * into "syntax" and "resource limit" match on this, not on the message.
   */
  public readonly depthExceeded: boolean;

  constructor(
    message: string,
    token?: Token | null,
    options?: { readonly depthExceeded?: boolean },
  ) {
    if (token) {
      super(`Parse error at ${token.line}:${token.column}: ${message}`);
    } else {
      super(`Parse error: ${message}`);
    }
    this.name = "GrammarParseError";
    this.token = token ?? null;
    this.depthExceeded = options?.depthExceeded ?? false;
  }
}

// =============================================================================
// DEPTH LIMITS — bounds on recursion the input controls
// =============================================================================

/**
 * The stable text of a depth-limit refusal. The full message is
 *
 *     Parse error at L:C: input nests deeper than the supported limit (N)
 *
 * where N is the `maxRuleDepth` in force, whichever limit refused. The same words are used by the Rust port
 * (`DEPTH_EXCEEDED_MESSAGE`), so a cross-language test can match one string.
 */
export const DEPTH_EXCEEDED_MESSAGE = "input nests deeper than the supported limit";

/**
 * The most grammar rules that may be open at once, counting the entry rule.
 * It is one of two depth limits; `FRAMES_PER_RULE` sets the other, and the
 * parser refuses at whichever it reaches first.
 *
 * Why there has to be a limit
 * ---------------------------
 *
 * The parser is recursive descent: entering a rule is a JavaScript call, and
 * every rule a rule refers to is another call on top of it. How deep those
 * calls go is decided by the *input*, not by the grammar:
 *
 *     ((((((((((1))))))))))      each "(" re-enters expression -> ... -> primary
 *     `${`${`${x}`}`}`           each "${" re-enters expression
 *
 * so a hostile token stream a few kilobytes long can ask for more calls than
 * the JavaScript stack holds, and the engine throws
 * `RangeError: Maximum call stack size exceeded`. That is a denial of
 * service, and an ugly one: a RangeError can surface from any frame, so a
 * caller cannot tell it from a real bug.
 *
 * With the limits, going one step past either throws an ordinary
 * `GrammarParseError` (`depthExceeded: true`) instead, long before the stack
 * runs out.
 *
 * What the rule count does and does not bound
 * -------------------------------------------
 *
 * Counting rules bounds the parse tree: no node is more than 256 levels
 * deep, so code that walks a tree this parser built recursively has a known
 * depth to plan for. It does not bound the stack on its own. Between one
 * rule and the next, the parser holds a frame for every grammar element on
 * the path (an alternation, a sequence, a group, a repetition, ...), and
 * how many that is depends on how the grammar is written. With the frame
 * limit removed, these overflowed Node's default 984 KB stack at very
 * different rule depths (Node 22, x64, a fresh process, so the frames are
 * the large unoptimized ones; a warmed-up JIT reaches about 1.5 times as
 * deep):
 *
 *     grammar (nesting shape)                         rules open at overflow
 *     ---------------------------------------------   ----------------------
 *     synthetic: e = "(" <20 wrappers> e ")" | "x"       146 to 272
 *     synthetic: e = "(" <40 wrappers> e ")" | "x"        79 to 157
 *     q              if (a) if (a) ... x;                    774
 *     apl            x = 1+(1+(1+( ...                       913
 *     synthetic: expr = expr "+" term | term ;
 *                term = "(" expr ")" | "1" ;   1+(1+(        943
 *     json           [[[[ ... ]]]]                         1,110
 *     csharp 7.0     class C { int x = ((( ... ; }         1,266
 *     ruby           x = ((( ...                           1,313
 *
 * So no rule count is safe for every grammar; the frame limit is what keeps
 * the stack bounded. 256 is kept as the cap on tree height and as the knob
 * callers turn: the frame limit scales with it.
 *
 * What it allows
 * --------------
 *
 * The limit counts rules, not source brackets. A grammar spends several
 * rules per nesting level of source: ts5.8 spends 21 per parenthesis and
 * 26 to reach the first expression. Real code needs far less than either
 * limit: across the 696 JavaScript files of the closurec differential
 * corpus that the es2025 grammar parses, the deepest needed 54 open rules
 * and 306 frames, and the deepest hand-written file measured needed 74
 * rules.
 *
 * Callers may lower the limit (`GrammarParserOptions.maxRuleDepth`) but not
 * raise it: a higher value is only safe on a bigger stack, and the parser
 * cannot check what stack it runs on.
 */
export const DEFAULT_MAX_RULE_DEPTH = 256;

/**
 * Frames the parser may hold per allowed rule: the frame limit is
 * `maxRuleDepth * FRAMES_PER_RULE`, 1,280 frames by default.
 *
 * What a frame is here
 * --------------------
 *
 * Every recursive path through the parser passes through `matchElement`:
 * a rule is entered only from a rule-reference element, and every element
 * kind that nests (sequence, alternation, group, optional, repetitions,
 * lookahead) calls `matchElement` again for what it contains. So the
 * parser counts, from above, the frames of its own on the stack:
 *
 *     matchElement             2   itself, plus the per-kind method it calls
 *                                  (matchSequence, matchRuleReference, ...;
 *                                  a group or optional calls none, so this
 *                                  counts one frame too many, never too few)
 *     parseRule                1   for as long as the rule is open
 *     finishRule               1   while it grows a left-recursive match,
 *                                  the one time it is on the descent path
 *
 * Everything else the parser calls (token matching, re-reads, tracing,
 * building a node) returns before the next element is tried, so it adds a
 * fixed amount on top, not an amount the input chooses. The count is
 * checked as each element is entered; at most two frames (`parseRule`,
 * `finishRule`) are added before the next check, so the parser never holds
 * more than the limit plus two.
 *
 * How the number was chosen
 * -------------------------
 *
 * With both limits removed, the frame count at the overflow of Node's
 * default stack (Node 22, x64 Linux, fresh process) was:
 *
 *     synthetic wrappers, W = 0 to 200, each element kind   6,783 to 14,486
 *       (the widest frame is a separated repetition: 6,783 to 7,021)
 *     synthetic left recursion  1+(1+(1+( ...                  7,068
 *     in-repo grammars, every nesting shape tried              7,143 to 10,198
 *
 * Frames are bigger on arm64: on a macOS arm64 CI runner (Node 22.23) the
 * separated-repetition wrappers overflowed at 5,819 and the sequence
 * wrappers at 6,117. The factor was 6 at first (1,536 frames), which left
 * 4.4 times headroom on x64 but only 3.8 on that runner, and the test
 * below caught it. At 5 the limit is 1,280 frames: 5,819 / 1,280 = 4.5
 * times below the earliest overflow seen anywhere, which also covers
 * whatever stack the caller was already using. A test in
 * `tests/depth-limit.test.ts` measures the overflow again on every run, for
 * the synthetic wrappers, the left-recursive grammar and the widest in-repo
 * grammars, and fails if the headroom ever drops below four times.
 *
 * What it costs
 * -------------
 *
 * A grammar written as `alternation -> sequence -> rule reference` spends 7
 * frames per rule level, so on nesting deep enough to hit a limit the frame
 * limit comes first: JSON arrays stop at 184 open rules (90 nested arrays
 * parse, 91 do not) rather than 256, q's `if` nesting, at 12.8 frames per
 * rule the widest measured, at 104, and csharp 7.0 and ruby parentheses
 * (5.7 and 5.5) at 226 and 232. Grammars spending 5 or fewer still reach
 * 256. Nothing real comes near: the deepest corpus file above needed 306
 * frames, under a quarter of the limit. A larger factor would let more
 * grammars reach 256 rules, but only by giving up the four times headroom
 * on arm64; at 6 it was 3.8 times.
 */
export const FRAMES_PER_RULE = 5;

/**
 * Validate `GrammarParserOptions.maxRuleDepth`: omitted means the default;
 * otherwise a whole number from 1 to the default. A value above the default
 * is refused rather than clamped, so a caller who meant to raise the limit
 * finds out at once instead of at the first deep input.
 */
function checkMaxRuleDepth(requested: number | undefined): number {
  if (requested === undefined) return DEFAULT_MAX_RULE_DEPTH;
  if (!Number.isSafeInteger(requested) || requested < 1 || requested > DEFAULT_MAX_RULE_DEPTH) {
    throw new RangeError(
      `maxRuleDepth must be a whole number from 1 to ${DEFAULT_MAX_RULE_DEPTH}, got ${String(requested)}`,
    );
  }
  return requested;
}

// =============================================================================
// MEMO ENTRY — Packrat memoization cache entry
// =============================================================================

interface MemoEntry {
  readonly children: ReadonlyArray<ASTNode | Token> | null;
  readonly endPos: number;
  readonly ok: boolean;
  /**
   * F12: the highest token index the computation looked at. A result
   * depends on every token up to it, including lookahead past `endPos`, so
   * re-reading any token at or before this index makes the entry stale.
   */
  readonly maxExamined: number;
  /**
   * A left-recursion guard or a growing seed: the rule is still being
   * computed at this position. Never invalidated, because the recursion
   * relies on it; the finished result replaces it.
   */
  readonly inProgress?: boolean;
}

/**
 * F12 re-lex budget: every attempt costs a rewind and lazy re-lexing, and
 * backtracking can repeat attempts, so the total is capped at
 * `RELEX_CAP_FACTOR x (relexable tokens seen) + RELEX_CAP_BASE`. Going over
 * fails the parse; the parser never guesses.
 */
export const RELEX_CAP_FACTOR = 4;
export const RELEX_CAP_BASE = 64;

/**
 * F12 work budget: one counter for everything a parse does once it has
 * re-read a token. The attempt cap bounds how many re-reads happen, not
 * what they cost, and undoing a re-read throws away memoized results, so
 * work after the first re-read is charged as a whole: every element match
 * (rule calls and memo hits included), every node rebuilt from the memo,
 * every skipped newline, every token lexed (plus the characters it
 * consumed) or reused, every override entry moved, every memo bucket
 * visited and entry moved. The total may not exceed
 *
 *     RELEX_WORK_FACTOR x (grammar rules) x (tokens seen)
 *       + RELEX_CHAR_FACTOR x (characters seen) + RELEX_WORK_BASE
 *
 * The character term keeps a file with one huge comment parseable now
 * that re-lexing is charged by the character.
 *
 * A packrat parse computes each rule at each position about once, so a
 * file that parses ordinarily spends a small multiple of rules x tokens;
 * the factor leaves a wide margin above that (see the calibration test).
 * Past it the parse fails closed. Charging every step, rather than the
 * steps one review found expensive, is what makes the bound hold for
 * paths nobody has thought of yet.
 */
export const RELEX_WORK_FACTOR = 16;
export const RELEX_CHAR_FACTOR = 8;
export const RELEX_WORK_BASE = 1 << 20;

// =============================================================================
// THE GRAMMAR-DRIVEN PARSER
// =============================================================================

/**
 * Options for configuring a GrammarParser instance.
 *
 * Properties:
 *   trace: When true, the parser emits a ``[TRACE]`` line to ``process.stderr``
 *       for each rule attempt, reporting the rule name, the current token
 *       index, the current token (type + value), and whether the rule
 *       matched or failed.
 *
 *       Example output::
 *
 *           [TRACE] rule 'qualified_rule' at token 5 (IDENT "h1") → match
 *           [TRACE] rule 'at_rule' at token 5 (IDENT "h1") → fail
 *
 *       Trace output goes to stderr so it does not interfere with any
 *       structured output written to stdout by the caller. This mirrors
 *       the convention used by many parser generators (yacc's ``YYDEBUG``,
 *       ANTLR's ``DiagnosticErrorListener``, etc.).
 */
export interface GrammarParserOptions {
  readonly trace?: boolean;
  readonly preserveSourceInfo?: boolean;
  /**
   * The most rules that may be open at once (see `DEFAULT_MAX_RULE_DEPTH`);
   * the frame limit is this times `FRAMES_PER_RULE`. A positive integer no
   * larger than the default; omitted, the default. Lower it for a smaller
   * stack or a tighter budget. It cannot be raised: the default is what
   * Node's own stack holds with headroom.
   */
  readonly maxRuleDepth?: number;
  /** Internal: set by `GrammarParser.withLexer`. */
  readonly _source?: TokenSource;
}

export class GrammarParser {
  private tokens: readonly Token[];

  /** F12: the lazy token source, when built with `withLexer`; else null. */
  private readonly source: TokenSource | null;

  /** F12: `expected + "\u0000" + found` -> lexer mode, from the relex rules. */
  private readonly relexModes: ReadonlyMap<string, string>;

  /**
   * F12: accepted re-reads, newest last, undone when their path fails.
   * Each keeps the memo entries it made stale, to put back on undo.
   */
  private readonly undoLog: Array<{ readonly undo: RelexUndo; readonly stash: Array<[string, MemoEntry]> }> = [];

  /** F12: re-lex attempts so far, for the cap. */
  private relexAttempts = 0;

  /** F12: parser work since the first re-read, for the work budget. */
  private work = 0;

  /** F12: lexing done before the first re-read, which the budget leaves out. */
  private workBeforeRelex = 0;

  /** F12: a lazy parser reads its source once; `parse()` is single-use. */
  private parsed = false;

  /** F12: highest token index looked at by the computation in progress. */
  private examined = 0;
  private readonly grammar: ParserGrammar;
  private pos: number;
  private readonly rules: ReadonlyMap<string, GrammarRule>;

  /** Index of each rule name for memo key generation. */
  private readonly ruleIndex: ReadonlyMap<string, number>;

  /** Whether newlines are significant in this grammar. */
  private readonly newlinesSignificant: boolean;

  /** Packrat memoization cache: [ruleIndex, position] -> MemoEntry. */
  private readonly memo: PackratMemo<MemoEntry>;

  /** Furthest position reached during parsing. */
  private furthestPos: number;

  /** What was expected at the furthest position. */
  private furthestExpected: string[];

  /** Pre-parse hooks: transform token list before parsing. */
  private _preParseHooks: Array<(tokens: Token[]) => Token[]> = [];

  /** Post-parse hooks: transform AST after parsing. */
  private _postParseHooks: Array<(ast: ASTNode) => ASTNode> = [];

  /** Whether trace mode is enabled. */
  private readonly trace: boolean;

  /** Whether AST nodes should retain token-derived source info. */
  private readonly preserveSourceInfo: boolean;

  /** The rule-depth limit in force (see `DEFAULT_MAX_RULE_DEPTH`). */
  private readonly maxRuleDepth: number;

  /** How many rules are open right now: the parser's own recursion depth. */
  private ruleDepth = 0;

  /** The frame-depth limit in force (see `FRAMES_PER_RULE`). */
  private readonly maxFrameDepth: number;

  /**
   * How many of the parser's own stack frames are open right now, counted
   * from above (see `FRAMES_PER_RULE`).
   */
  private frameDepth = 0;

  /** Height in nodes of each node this parser built (see `buildNode`). */
  private readonly heights = new WeakMap<ASTNode, number>();

  /**
   * The depth-limit error, once thrown. It is fatal and sticky: the parse
   * unwound without tidying the memo, so a second `parse()` on this parser
   * throws the same error instead of reading a half-built memo.
   */
  private depthError: GrammarParseError | null = null;

  constructor(tokens: readonly Token[], grammar: ParserGrammar, options?: GrammarParserOptions) {
    this.maxRuleDepth = checkMaxRuleDepth(options?.maxRuleDepth);
    this.maxFrameDepth = this.maxRuleDepth * FRAMES_PER_RULE;
    this.tokens = tokens;
    this.source = options?._source ?? null;
    if (this.source !== null) {
      if (attachedSources.has(this.source)) {
        throw new GrammarParseError("This token source already drives a parser; build a new one withLexer");
      }
      attachedSources.add(this.source);
    }
    // Every way of building a parser is held to the caps, not only
    // withLexer (which also checks before it claims the lexer).
    checkRelexSize(grammar);
    const relexModes = new Map<string, string>();
    for (const rule of grammar.relex ?? []) {
      for (const from of rule.from) {
        relexModes.set(`${rule.target}\u0000${from}`, rule.mode);
      }
    }
    this.relexModes = relexModes;
    this.grammar = grammar;
    this.pos = 0;
    this.memo = new PackratMemo(this.source !== null);
    this.furthestPos = 0;
    this.furthestExpected = [];
    this.trace = options?.trace ?? false;
    this.preserveSourceInfo = options?.preserveSourceInfo ?? false;

    const ruleMap = new Map<string, GrammarRule>();
    const ruleIndex = new Map<string, number>();
    for (let i = 0; i < grammar.rules.length; i++) {
      const rule = grammar.rules[i];
      ruleMap.set(rule.name, rule);
      ruleIndex.set(rule.name, i);
    }
    this.rules = ruleMap;
    this.ruleIndex = ruleIndex;
    this.newlinesSignificant = this.grammarReferencesNewline();
  }

  /**
   * A parser that pulls tokens from `lexer` as it goes (F12), so the
   * grammar's `relex:` rules can correct the lexer's first guess.
   *
   * When the grammar expects token T, finds U, and a relex rule says
   * "T from U in mode M", the parser asks the lexer to read that token
   * again in mode M. If the result is a T the parse goes on; later tokens
   * are re-read as the parser reaches them. If the path that needed it
   * fails, the re-read is undone, so other alternatives see the original
   * tokens.
   *
   *     const lexer = new GrammarLexer(source, TOKENS);
   *     const ast = GrammarParser.withLexer(lexer, GRAMMAR).parse();
   *
   * A grammar without relex rules parses exactly as it does from
   * `tokenize()` output. Pre-parse hooks need the whole token list and
   * are refused.
   *
   * @param lexer - A lexer at the start of its input (offset 0) that no
   *   other parser has claimed; `GrammarLexer` qualifies. The parser claims
   *   it for good. Moving it during the parse throws `LexerMovedError`.
   * @throws LexerInUseError when the lexer is not at offset 0 or another
   *   parser has claimed it.
   * @throws GrammarParseError when a grammar built in code has more relex
   *   rules, sources per rule or (target, from) pairs than a `relex:`
   *   section may declare.
   */
  static withLexer<S>(
    lexer: ResumableLexer<S>,
    grammar: ParserGrammar,
    options?: Omit<GrammarParserOptions, "_source">,
  ): GrammarParser {
    checkRelexSize(grammar);
    const relexable = (grammar.relex ?? []).flatMap((rule) => rule.from);
    const source = new LexerTokenSource(lexer, relexable);
    return new GrammarParser([], grammar, { ...options, _source: source });
  }

  /**
   * Whether newlines are treated as significant tokens in this grammar.
   */
  isNewlinesSignificant(): boolean {
    return this.newlinesSignificant;
  }

  /**
   * Register a token transform to run before parsing.
   *
   * The hook receives the token list and returns a (possibly modified)
   * token list. Multiple hooks compose left-to-right.
   */
  addPreParse(hook: (tokens: Token[]) => Token[]): void {
    this._preParseHooks.push(hook);
  }

  /**
   * Register an AST transform to run after parsing.
   *
   * The hook receives the final AST and returns a (possibly modified)
   * AST. Multiple hooks compose left-to-right.
   */
  addPostParse(hook: (ast: ASTNode) => ASTNode): void {
    this._postParseHooks.push(hook);
  }

  /**
   * Parse the token stream using the first grammar rule as entry point.
   */
  parse(): ASTNode {
    if (this.depthError !== null) throw this.depthError;
    // Both depth counters start from zero, whatever an earlier call left.
    this.ruleDepth = 0;
    this.frameDepth = 0;
    if (this.source !== null) {
      if (this.parsed) {
        throw new GrammarParseError("This parser already ran; build a new one withLexer");
      }
      this.parsed = true;
    }
    // Stage 1: Pre-parse hooks transform the token list.
    if (this._preParseHooks.length > 0 && this.source !== null) {
      throw new GrammarParseError(
        "Pre-parse hooks need the whole token list; a parser built withLexer reads tokens lazily",
      );
    }
    if (this._preParseHooks.length > 0) {
      let mutableTokens = [...this.tokens];
      for (const hook of this._preParseHooks) {
        mutableTokens = hook(mutableTokens);
      }
      this.tokens = mutableTokens;
    }

    if (this.grammar.rules.length === 0) {
      throw new GrammarParseError("Grammar has no rules");
    }

    const entryRule = this.grammar.rules[0];
    const result = this.parseRule(entryRule.name);

    if (result === null) {
      const tok = this.current();
      if (this.furthestExpected.length > 0) {
        const expected = this.furthestExpected.join(" or ");
        const furthestTok = this.hasToken(this.furthestPos)
          ? this.tokenAt(this.furthestPos)
          : tok;
        throw new GrammarParseError(
          `Expected ${expected}, got ${JSON.stringify(furthestTok.value)}`,
          furthestTok,
        );
      }
      throw new GrammarParseError("Failed to parse", tok);
    }

    // Skip trailing newlines
    while (
      this.hasToken(this.pos) &&
      this.current().type === "NEWLINE"
    ) {
      this.pos++;
    }

    // Verify all tokens consumed
    if (
      this.hasToken(this.pos) &&
      this.current().type !== "EOF"
    ) {
      const tok = this.current();
      if (this.furthestExpected.length > 0 && this.furthestPos > this.pos) {
        const expected = this.furthestExpected.join(" or ");
        const furthestTok = this.hasToken(this.furthestPos)
          ? this.tokenAt(this.furthestPos)
          : tok;
        throw new GrammarParseError(
          `Expected ${expected}, got ${JSON.stringify(furthestTok.value)}`,
          furthestTok,
        );
      }
      throw new GrammarParseError(
        `Unexpected token: ${JSON.stringify(tok.value)}`,
        tok,
      );
    }

    // Stage 2: Post-parse hooks transform the AST.
    let ast: ASTNode = result;
    for (const hook of this._postParseHooks) {
      ast = hook(ast);
    }

    return ast;
  }

  // =========================================================================
  // HELPERS
  // =========================================================================

  private current(): Token {
    return this.tokenAt(this.pos);
  }

  /**
   * The token at `index`; past the end, the last token (EOF). Every token
   * read goes through here, so the memo knows how far each result looked.
   */
  private tokenAt(index: number): Token {
    if (index > this.examined) this.examined = index;
    if (this.source !== null) {
      const token = this.source.tokenAt(index);
      // Once anything was re-read, reading on can re-lex a dropped suffix:
      // that work counts against the budget wherever it happens.
      if (this.relexAttempts > 0) this.checkWorkBudget();
      return token;
    }
    if (index < this.tokens.length) return this.tokens[index];
    return this.tokens[this.tokens.length - 1]; // EOF
  }

  /**
   * Whether `index` names a real token. A lazy source always ends in EOF
   * and answers EOF past it, so every index qualifies; a token array may
   * have been built without EOF.
   */
  private hasToken(index: number): boolean {
    return this.source !== null || index < this.tokens.length;
  }

  // =========================================================================
  // F12: RE-READING TOKENS
  // =========================================================================

  /**
   * Try to re-read the token at `this.pos` as `expectedType`, per the
   * grammar's relex rules. On success the re-read is logged for undo and
   * the new token returned; otherwise nothing changes.
   */
  private tryRelex(expectedType: string, found: Token): Token | null {
    if (this.source === null) return null;
    const mode = this.relexModes.get(`${expectedType}\u0000${found.type}`);
    if (mode === undefined) return null;

    const cap = RELEX_CAP_FACTOR * this.source.relexableCount() + RELEX_CAP_BASE;
    if (this.relexAttempts >= cap) {
      throw new GrammarParseError(
        `Re-lex limit exceeded (${cap} attempts); the input is too ambiguous to parse`,
        found,
      );
    }
    if (this.relexAttempts === 0) this.workBeforeRelex = this.source.workCount();
    this.relexAttempts += 1;
    this.checkWorkBudget();

    // Look before committing: a reading that does not fit changes nothing
    // and costs one token. (Committing then undoing moved every override
    // after this token, twice: quadratic for a walk that tries a re-read at
    // each token below many accepted ones.)
    const peeked = this.source.peekAt(this.pos, mode);
    if (peeked.type !== expectedType || peeked.type === LEX_ERROR) return null;
    const { token, undo } = this.source.relexAt(this.pos, mode);
    if (token.type !== expectedType || token.type === LEX_ERROR) {
      // A source whose peek and commit disagree; never keep such a reading.
      this.source.undo(undo);
      return null;
    }
    this.undoLog.push({ undo, stash: this.takeStale(this.pos) });
    this.resetFurthest(this.pos);
    return token;
  }

  /**
   * Undo re-reads newer than `mark`, newest first.
   *
   * Memo bookkeeping, for a re-read of token p:
   *
   *   accept   entries that looked at token p or later were computed from
   *            the old tokens: move them into the undo record (the stash);
   *   undo     entries that looked at p or later were computed from the
   *            new tokens: drop them; then put the stash back, because the
   *            old tokens are back exactly.
   *
   * Undo runs newest first, so each undo sees the memo as it was right
   * after its own accept plus later work, and every entry lives in one
   * place at a time. Backtracking therefore never recomputes, or re-reads,
   * what it had already worked out for the original tokens.
   */
  private rollback(mark: number): void {
    while (this.undoLog.length > mark) {
      const { undo, stash } = this.undoLog.pop()!;
      this.source!.undo(undo);
      this.takeStale(undo.index);
      for (const [key, entry] of stash) this.memo.set(key, entry);
      this.work += stash.length;
      this.resetFurthest(undo.index);
      this.checkWorkBudget();
    }
  }

  /**
   * Remove and return the finished memo entries that looked at token
   * `index` or later. In-progress entries stay: the recursion that made
   * them still relies on them, and its finished result replaces them.
   */
  private takeStale(index: number): Array<[string, MemoEntry]> {
    const { taken, work } = this.memo.takeFrom(index);
    this.work += work + taken.length;
    return taken;
  }

  /**
   * Fail closed once re-reading has cost more than the budget allows.
   * Checked before every re-read, after every undo and on every token read
   * once anything was re-read, so no stretch of work escapes it.
   */
  private checkWorkBudget(): void {
    const source = this.source!;
    const budget = this.workBudget();
    const spent = this.work + source.workCount() - this.workBeforeRelex;
    if (spent > budget) {
      throw new GrammarParseError(
        `Re-lex work budget exceeded (${spent} > ${budget}); the input is too ambiguous to parse`,
        source.tokenAt(this.pos),
      );
    }
  }

  /**
   * F12 accounting so far: re-read attempts, work charged since the first
   * re-read, and the budget it may not exceed at the current input size.
   * Read-only; for tests and diagnostics.
   */
  relexStats(): { readonly attempts: number; readonly work: number; readonly budget: number } {
    if (this.source === null) return { attempts: 0, work: 0, budget: 0 };
    const work = this.relexAttempts === 0
      ? 0
      : this.work + this.source.workCount() - this.workBeforeRelex;
    return { attempts: this.relexAttempts, work, budget: this.workBudget() };
  }

  /** The work budget at the input size seen so far (see RELEX_WORK_FACTOR). */
  private workBudget(): number {
    const source = this.source!;
    return RELEX_WORK_FACTOR * Math.max(this.rules.size, 1) * source.tokensSeen() +
      RELEX_CHAR_FACTOR * source.charsSeen() + RELEX_WORK_BASE;
  }

  /** Charge `units` of work once anything was re-read, and check the budget. */
  private charge(units: number): void {
    if (this.relexAttempts === 0) return;
    this.work += units;
    this.checkWorkBudget();
  }

  /** Failure information recorded at or past `index` described other tokens. */
  private resetFurthest(index: number): void {
    if (this.furthestPos >= index) {
      this.furthestPos = 0;
      this.furthestExpected = [];
    }
  }

  private recordFailure(expected: string): void {
    if (this.pos > this.furthestPos) {
      this.furthestPos = this.pos;
      this.furthestExpected = [expected];
    } else if (this.pos === this.furthestPos) {
      if (!this.furthestExpected.includes(expected)) {
        this.furthestExpected.push(expected);
      }
    }
  }

  // =========================================================================
  // NEWLINE DETECTION
  // =========================================================================

  private grammarReferencesNewline(): boolean {
    for (const rule of this.grammar.rules) {
      if (this.elementReferencesNewline(rule.body)) {
        return true;
      }
    }
    return false;
  }

  private elementReferencesNewline(element: GrammarElement): boolean {
    switch (element.type) {
      case "token_reference":
        return element.name === "NEWLINE";
      case "sequence":
        return element.elements.some((e) => this.elementReferencesNewline(e));
      case "alternation":
        return element.choices.some((c) => this.elementReferencesNewline(c));
      case "repetition":
      case "optional":
      case "group":
      case "positive_lookahead":
      case "negative_lookahead":
      case "one_or_more":
        return this.elementReferencesNewline(element.element);
      case "separated_repetition":
        return (
          this.elementReferencesNewline(element.element) ||
          this.elementReferencesNewline(element.separator)
        );
      default:
        return false;
    }
  }

  // =========================================================================
  // RULE PARSING (with packrat memoization)
  // =========================================================================

  private parseRule(ruleName: string): ASTNode | null {
    const rule = this.rules.get(ruleName);
    if (!rule) {
      return null;
    }

    // Check memo cache
    const idx = this.ruleIndex.get(ruleName);
    if (idx !== undefined) {
      const cached = this.memo.get(`${idx},${this.pos}`);
      if (cached !== undefined) return this.replayMemo(ruleName, cached);
    }

    // Depth limit. It comes after the memo check on purpose: a memo hit
    // replays a finished result (or a left-recursion seed) without calling
    // anything, so it costs no stack and answers exactly what an unlimited
    // parse would. Only real descent is refused.
    //
    // The refusal is thrown, not returned as a failure. A failure would be
    // memoized and backtracked past like any other: an alternation would
    // try its next choice, an optional would match nothing, a negative
    // lookahead would succeed. Then input nested too deep for one reading
    // could steer the parse into a different, more lenient reading and come
    // back as a success with the wrong tree. Throwing unwinds the whole
    // parse instead: nothing is cached, no alternative runs, and no re-read
    // undo or budget check sees a half-finished state, because the parse is
    // over. It fails closed.
    if (this.ruleDepth >= this.maxRuleDepth) this.refuseDepth();
    this.ruleDepth += 1;
    this.frameDepth += 1;

    const startPos = this.pos;
    // F12: track how far this rule looks, apart from its caller.
    const outerExamined = this.examined;
    this.examined = startPos;

    // Left-recursion guard: seed the memo with a failure entry BEFORE
    // parsing the rule body. If the rule references itself (directly or
    // indirectly) at the same position, the memo check above will find
    // this failure entry and return null, breaking the infinite recursion.
    //
    // After the initial parse, if it succeeded, we iteratively try to
    // grow the match (see `finishRule`). This is the standard technique for
    // handling left recursion in packrat parsers (Warth et al., "Packrat
    // Parsers Can Support Left Recursion", 2008).
    if (idx !== undefined) {
      this.memo.set(`${idx},${startPos}`, {
        children: null, endPos: startPos, ok: false, maxExamined: startPos, inProgress: true,
      });
    }

    // Emit a [TRACE] line before attempting the rule (if trace mode is on).
    // We capture the current token here, before matchElement() advances pos,
    // so the trace line shows the token *at the point of attempt*, not after.
    // Format: [TRACE] rule '<name>' at token <index> (<TYPE> "<value>") → match|fail
    if (this.trace) this.traceAttempt(ruleName, startPos);

    // Stack economy: this frame stays on the stack for as long as the rule's
    // body is being matched, which for nested input is the whole descent.
    // So it holds only what the descent needs; caching the result, growing
    // a left-recursive match and building the node happen in `finishRule`,
    // a frame that exists only after the body has returned.
    const children = this.matchElement(rule.body);
    return this.finishRule(rule, idx, startPos, outerExamined, children);
  }

  /** Replay a memoized result for the rule at `this.pos`. */
  private replayMemo(ruleName: string, cached: MemoEntry): ASTNode | null {
    if (cached.maxExamined > this.examined) this.examined = cached.maxExamined;
    if (this.source !== null) this.charge(1 + (cached.children?.length ?? 0));
    this.pos = cached.endPos;
    if (!cached.ok) {
      return null;
    }
    return this.buildNode(
      ruleName,
      cached.children as ReadonlyArray<ASTNode | Token>,
    );
  }

  /**
   * Throw the fatal depth-limit error (see `DEFAULT_MAX_RULE_DEPTH` and
   * `FRAMES_PER_RULE`), and keep it so a later `parse()` on this parser
   * throws it again. The rule, frame and tree-height limits all refuse
   * with this one error; the number in it is `maxRuleDepth`, the one knob a
   * caller sets, from which the other two follow.
   */
  private refuseDepth(): never {
    this.depthError = new GrammarParseError(
      `${DEPTH_EXCEEDED_MESSAGE} (${this.maxRuleDepth})`,
      this.current(),
      { depthExceeded: true },
    );
    throw this.depthError;
  }

  private traceAttempt(ruleName: string, startPos: number): void {
    const tok = this.current();
    writeTrace(
      `[TRACE] rule '${ruleName}' at token ${startPos} (${tok.type} "${tok.value}") → `
    );
  }

  /**
   * The second half of `parseRule`, once the body has been matched once:
   * trace the outcome, memoize it, grow a left-recursive match, and build
   * the node. Closes the rule for the depth count.
   */
  private finishRule(
    rule: GrammarRule,
    idx: number | undefined,
    startPos: number,
    outerExamined: number,
    first: Array<ASTNode | Token> | null,
  ): ASTNode | null {
    let children = first;

    // Emit the match/fail outcome, completing the line started above.
    if (this.trace) {
      writeTrace(children !== null ? "match\n" : "fail\n");
    }

    // Cache result
    if (idx !== undefined) {
      const key = `${idx},${startPos}`;
      if (children !== null) {
        this.memo.set(key, {
          children, endPos: this.pos, ok: true, maxExamined: this.examined, inProgress: true,
        });
      } else {
        this.memo.set(key, {
          children: null, endPos: this.pos, ok: false, maxExamined: this.examined,
        });
      }

      // If the initial parse succeeded, iteratively try to grow the match.
      // Each iteration re-parses the rule body with the previous successful
      // result cached, allowing the left-recursive alternative to consume
      // more input.
      if (children !== null) {
        // While the match grows, this frame sits on the descent path too.
        this.frameDepth += 1;
        for (;;) {
          const prevEnd = this.pos;
          this.pos = startPos;
          this.memo.set(key, {
            children, endPos: prevEnd, ok: true, maxExamined: this.examined, inProgress: true,
          });
          const mark = this.undoLog.length;
          const newChildren = this.matchElement(rule.body);
          if (newChildren === null || this.pos <= prevEnd) {
            // Could not grow the match — restore the best result, and the
            // tokens it was built from (F12: undo re-reads this try made).
            this.rollback(mark);
            this.pos = prevEnd;
            this.memo.set(key, {
              children, endPos: prevEnd, ok: true, maxExamined: this.examined,
            });
            break;
          }
          children = newChildren;
        }
        this.frameDepth -= 1;
      }
    }

    const ruleExamined = this.examined;
    this.examined = Math.max(outerExamined, ruleExamined);
    this.ruleDepth -= 1;
    this.frameDepth -= 1;

    if (children === null) {
      this.pos = startPos;
      this.recordFailure(rule.name);
      return null;
    }

    return this.buildNode(rule.name, children);
  }

  // =========================================================================
  // ELEMENT MATCHING
  // =========================================================================
  //
  // Stack economy. Nested input recurses through these methods, and every
  // frame on that path costs stack whether or not its locals are in use, so
  // the stack a frame costs is what bounds `FRAMES_PER_RULE`.
  // `matchElement` is a small dispatcher, and each element kind with local
  // state has its own small method, so a frame only reserves the slots of
  // the kind it is matching. (One method with every case in a single
  // `switch` reserved all the cases' slots in every frame: 39 registers,
  // about 2.5 times the stack per rule level.) Loops are indexed rather
  // than `for...of`, which reserves extra slots for the iterator.

  /**
   * Match one element. F12: if it fails, re-reads made while trying it
   * are undone, so whatever is tried next sees the original tokens.
   */
  private matchElement(
    element: GrammarElement,
  ): Array<ASTNode | Token> | null {
    // Frame-depth limit (see `FRAMES_PER_RULE`): two frames, this one and
    // the per-kind method it calls. Checked before any work, and given back
    // at the single return below.
    if (this.frameDepth + 2 > this.maxFrameDepth) this.refuseDepth();
    this.frameDepth += 2;
    if (this.source !== null) this.charge(1);
    const mark = this.undoLog.length;
    let result: Array<ASTNode | Token> | null;
    switch (element.type) {
      case "sequence":
        result = this.matchSequence(element.elements);
        break;
      case "alternation":
        result = this.matchAlternation(element.choices);
        break;
      case "repetition":
        result = this.matchRepeated(element.element, []);
        break;
      case "optional":
        // Zero or one: a failed match is an empty success.
        result = this.matchElement(element.element) ?? [];
        break;
      case "group":
        // Just a parenthesized sub-expression.
        result = this.matchElement(element.element);
        break;
      case "token_reference":
        result = this.matchTokenReference(element.name);
        break;
      case "rule_reference":
        result = this.matchRuleReference(element.name);
        break;
      case "literal":
        result = this.matchLiteral(element.value);
        break;
      // Extension: syntactic predicates (lookahead without consuming).
      case "positive_lookahead":
        result = this.matchLookahead(element.element) ? [] : null;
        break;
      case "negative_lookahead":
        result = this.matchLookahead(element.element) ? null : [];
        break;
      case "adjacency_predicate":
        result = this.adjacencyHolds(element.predicate) ? [] : null;
        break;
      // Extension: one required match, then zero or more.
      case "one_or_more":
        result = this.matchOneOrMore(element.element);
        break;
      // Extension: element { separator element }.
      case "separated_repetition":
        result = this.matchSeparated(element.element, element.separator, element.atLeastOne);
        break;
      default:
        result = null;
    }
    if (result === null && this.undoLog.length > mark) this.rollback(mark);
    this.frameDepth -= 2;
    return result;
  }

  /** `A B C`: match each in turn; all must succeed. */
  private matchSequence(
    elements: readonly GrammarElement[],
  ): Array<ASTNode | Token> | null {
    const savePos = this.pos;
    const children: Array<ASTNode | Token> = [];
    for (let i = 0; i < elements.length; i++) {
      const result = this.matchElement(elements[i]);
      if (result === null) {
        this.pos = savePos;
        return null;
      }
      appendAll(children, result);
    }
    return children;
  }

  /** `A | B | C`: try each from the same position; the first match wins. */
  private matchAlternation(
    choices: readonly GrammarElement[],
  ): Array<ASTNode | Token> | null {
    const savePos = this.pos;
    for (let i = 0; i < choices.length; i++) {
      this.pos = savePos;
      const result = this.matchElement(choices[i]);
      if (result !== null) {
        return result;
      }
    }
    this.pos = savePos;
    return null;
  }

  /**
   * `{ A }`: match zero or more times, appending to `children`. Shared with
   * `matchOneOrMore`, which passes the first match in.
   */
  private matchRepeated(
    element: GrammarElement,
    children: Array<ASTNode | Token>,
  ): Array<ASTNode | Token> {
    while (true) {
      const saveRep = this.pos;
      const repMark = this.undoLog.length;
      const result = this.matchElement(element);
      // A zero-width success provides no starting position for another
      // iteration. Undo its speculation just as for a failed match.
      if (result === null || this.pos === saveRep) {
        this.rollback(repMark);
        this.pos = saveRep;
        break;
      }
      appendAll(children, result);
    }
    return children;
  }

  /** One required match, then zero or more additional. */
  private matchOneOrMore(
    element: GrammarElement,
  ): Array<ASTNode | Token> | null {
    const savePos = this.pos;
    const first = this.matchElement(element);
    if (first === null) {
      this.pos = savePos;
      return null;
    }
    return this.matchRepeated(element, [...first]);
  }

  /** A lowercase name: recursively parse that grammar rule. */
  private matchRuleReference(name: string): Array<ASTNode | Token> | null {
    const savePos = this.pos;
    const node = this.parseRule(name);
    if (node !== null) {
      return [node];
    }
    this.pos = savePos;
    return null;
  }

  /** A quoted literal: match a token whose text is exactly `value`. */
  private matchLiteral(value: string): Array<ASTNode | Token> | null {
    let token = this.current();
    // Skip insignificant newlines before literal matching
    if (!this.newlinesSignificant) {
      while (token.type === "NEWLINE") {
        this.pos++;
        if (this.source !== null) this.charge(1);
        token = this.current();
      }
    }
    // A LEX_ERROR is text that lexed as nothing; it never matches.
    if (token.value === value && token.type !== LEX_ERROR) {
      this.pos++;
      return [token];
    }
    this.recordFailure(`"${value}"`);
    return null;
  }

  /**
   * Whether `element` matches here, consuming nothing. F12: a lookahead
   * consumes no tokens, so it keeps no re-reads either.
   */
  private matchLookahead(element: GrammarElement): boolean {
    const savePos = this.pos;
    const mark = this.undoLog.length;
    const result = this.matchElement(element);
    this.rollback(mark);
    this.pos = savePos;
    return result !== null;
  }

  /**
   * Find the next significant token and its leading gap without moving the
   * cursor. Token-source reads count toward the memoized lookahead extent.
   */
  private nextTokenGap(from: number): { index: number; flags: number } {
    let index = from;
    let flags = 0;
    let token = this.hasToken(index) ? this.tokenAt(index) : undefined;
    while (!this.newlinesSignificant && token?.type === "NEWLINE") {
      flags |= TOKEN_PRECEDED_BY_SPACE | TOKEN_PRECEDED_BY_NEWLINE;
      index++;
      if (this.source !== null) this.charge(1);
      token = this.hasToken(index) ? this.tokenAt(index) : undefined;
    }
    // Token sources already return their terminal EOF past the end. An
    // array can do the same if it actually contains an EOF token.
    if (token === undefined && this.tokens[this.tokens.length - 1]?.type === "EOF") {
      token = this.tokenAt(index);
    }
    return { index, flags: flags | (token?.flags ?? 0) };
  }

  private adjacencyHolds(predicate: AdjacencyPredicate): boolean {
    const next = this.nextTokenGap(this.pos);
    switch (predicate) {
      case "space_before":
        return (next.flags & TOKEN_PRECEDED_BY_SPACE) !== 0;
      case "no_space_before":
        return (next.flags & TOKEN_PRECEDED_BY_SPACE) === 0;
      case "newline_before":
        return (next.flags & TOKEN_PRECEDED_BY_NEWLINE) !== 0;
      case "no_newline_before":
        return (next.flags & TOKEN_PRECEDED_BY_NEWLINE) === 0;
      case "space_after_next":
        return (this.nextTokenGap(next.index + 1).flags & TOKEN_PRECEDED_BY_SPACE) !== 0;
      case "no_space_after_next":
        return (this.nextTokenGap(next.index + 1).flags & TOKEN_PRECEDED_BY_SPACE) === 0;
    }
  }

  /**
   * `element { separator element }`, or with `atLeastOne` false
   * `[ element { separator element } ]`.
   */
  private matchSeparated(
    element: GrammarElement,
    separator: GrammarElement,
    atLeastOne: boolean,
  ): Array<ASTNode | Token> | null {
    const savePos = this.pos;
    const first = this.matchElement(element);
    if (first === null) {
      this.pos = savePos;
      if (atLeastOne) return null;
      return []; // zero occurrences is valid
    }
    const children: Array<ASTNode | Token> = [...first];
    while (true) {
      const saveSep = this.pos;
      // F12: a separator re-read without a following element is undone.
      const sepMark = this.undoLog.length;
      const sep = this.matchElement(separator);
      if (sep === null) {
        this.pos = saveSep;
        break;
      }
      const next = this.matchElement(element);
      if (next === null || this.pos === saveSep) {
        this.rollback(sepMark);
        this.pos = saveSep;
        break;
      }
      appendAll(children, sep);
      appendAll(children, next);
    }
    return children;
  }

  // =========================================================================
  // TOKEN REFERENCE MATCHING
  // =========================================================================

  private matchTokenReference(
    expectedType: string,
  ): Array<ASTNode | Token> | null {
    let token = this.current();

    // Skip newlines when matching non-NEWLINE tokens (if insignificant)
    if (!this.newlinesSignificant && expectedType !== "NEWLINE") {
      while (token.type === "NEWLINE") {
        this.pos++;
        if (this.source !== null) this.charge(1);
        token = this.current();
      }
    }

    if (token.type === expectedType && token.type !== LEX_ERROR) {
      this.pos++;
      return [token];
    }

    // F12: the lexer may have guessed wrong; the grammar decides.
    const relexed = this.tryRelex(expectedType, token);
    if (relexed !== null) {
      this.pos++;
      return [relexed];
    }

    this.recordFailure(expectedType);
    return null;
  }

  /**
   * Build a node, refusing one taller than the depth limit.
   *
   * The rule-depth count bounds the parser's own recursion, but not the
   * height of the tree it builds: growing a left-recursive match is a loop,
   * and each turn wraps the previous result in one more node, so
   * `expr = expr PLUS NUMBER | NUMBER` on `1 + 1 + ... + 1` builds a tree
   * as tall as the chain is long while one rule is open. Everything that
   * walks that tree recursively (finding a node's first token below, and
   * `walkAST`, `findNodes`, `collectTokens` and every consumer's own walk
   * afterwards) would overflow the stack on a long enough chain. So the
   * height, counted in nodes, is held to the same limit as the depth: no
   * tree this parser returns is taller than `maxRuleDepth`.
   */
  private buildNode(
    ruleName: string,
    children: ReadonlyArray<ASTNode | Token>,
  ): ASTNode {
    let height = 1;
    for (let i = 0; i < children.length; i++) {
      const child = children[i];
      if (isASTNode(child)) {
        const below = this.heights.get(child) ?? 1;
        if (below >= height) height = below + 1;
      }
    }
    if (height > this.maxRuleDepth) this.refuseDepth();

    const pos = computeNodePosition(children);
    const sourceInfo = this.preserveSourceInfo
      ? computeNodeSourceInfo(children)
      : null;

    const node: ASTNode = {
      ruleName,
      children,
      ...(pos ?? {}),
      ...(sourceInfo ?? {}),
    };
    this.heights.set(node, height);
    return node;
  }
}

/**
 * Append `items` to `target` in place. A loop rather than
 * `target.push(...items)`: spreading passes every item as a call argument,
 * and a long enough list (a repetition with many thousands of matches)
 * overflows the stack on its own.
 */
function appendAll<T>(target: T[], items: readonly T[]): void {
  for (let i = 0; i < items.length; i++) target.push(items[i]);
}

// ===========================================================================
// AST POSITION COMPUTATION
// ===========================================================================

/**
 * Compute the start and end positions of an AST node from its children.
 *
 * Walks the children tree to find the first and last leaf tokens,
 * then uses their line/column as the node's span. Returns undefined
 * if the children array contains no tokens (e.g., empty repetition).
 */
function computeNodePosition(
  children: ReadonlyArray<ASTNode | Token>,
): { startLine: number; startColumn: number; endLine: number; endColumn: number } | null {
  const first = findFirstToken(children);
  const last = findLastToken(children);
  if (!first || !last) return null;
  return {
    startLine: first.line,
    startColumn: first.column,
    endLine: last.line,
    endColumn: last.column,
  };
}

function computeNodeSourceInfo(
  children: ReadonlyArray<ASTNode | Token>,
): {
  startOffset?: number;
  endOffset?: number;
  firstTokenIndex?: number;
  lastTokenIndex?: number;
  leadingTrivia?: readonly Trivia[];
} | null {
  const first = findFirstToken(children);
  const last = findLastToken(children);
  if (!first || !last) {
    return null;
  }

  const info: {
    startOffset?: number;
    endOffset?: number;
    firstTokenIndex?: number;
    lastTokenIndex?: number;
    leadingTrivia?: readonly Trivia[];
  } = {};

  if (first.startOffset !== undefined) {
    info.startOffset = first.startOffset;
  }
  if (last.endOffset !== undefined) {
    info.endOffset = last.endOffset;
  }
  if (first.tokenIndex !== undefined) {
    info.firstTokenIndex = first.tokenIndex;
  }
  if (last.tokenIndex !== undefined) {
    info.lastTokenIndex = last.tokenIndex;
  }
  if (first.leadingTrivia !== undefined) {
    info.leadingTrivia = first.leadingTrivia;
  }

  return info;
}

function findFirstToken(children: ReadonlyArray<ASTNode | Token>): Token | null {
  for (const child of children) {
    if (isASTNode(child)) {
      const tok = findFirstToken(child.children);
      if (tok) return tok;
    } else {
      return child;
    }
  }
  return null;
}

function findLastToken(children: ReadonlyArray<ASTNode | Token>): Token | null {
  for (let i = children.length - 1; i >= 0; i--) {
    const child = children[i];
    if (isASTNode(child)) {
      const tok = findLastToken(child.children);
      if (tok) return tok;
    } else {
      return child;
    }
  }
  return null;
}

// ===========================================================================
// AST WALKING UTILITIES
// ===========================================================================

/**
 * Visitor interface for walkAST.
 *
 * Both callbacks are optional. Each receives the current node and its parent
 * (null for the root). Returning an ASTNode replaces the visited node;
 * returning void keeps the original.
 */
export interface ASTVisitor {
  enter?(node: ASTNode, parent: ASTNode | null): ASTNode | void;
  leave?(node: ASTNode, parent: ASTNode | null): ASTNode | void;
}

/**
 * Depth-first walk of an AST tree with enter/leave visitor callbacks.
 *
 * Visitor callbacks can return a replacement node or void (keep original).
 * Token children are not visited — only ASTNode children are walked.
 *
 * This is the generic traversal primitive. Language packages use it for
 * cover grammar rewriting, desugaring, and semantic analysis.
 */
export function walkAST(node: ASTNode, visitor: ASTVisitor): ASTNode {
  return walkNode(node, null, visitor);
}

function walkNode(
  node: ASTNode,
  parent: ASTNode | null,
  visitor: ASTVisitor,
): ASTNode {
  // Enter phase — visitor may replace the node.
  let current = node;
  if (visitor.enter) {
    const replacement = visitor.enter(current, parent);
    if (replacement !== undefined) {
      current = replacement;
    }
  }

  // Walk children recursively.
  let childrenChanged = false;
  const newChildren: Array<ASTNode | Token> = [];
  for (const child of current.children) {
    if (isASTNode(child)) {
      const walked = walkNode(child, current, visitor);
      if (walked !== child) childrenChanged = true;
      newChildren.push(walked);
    } else {
      newChildren.push(child);
    }
  }

  // If children changed, create a new node with updated children.
  if (childrenChanged) {
    current = { ...current, children: newChildren };
  }

  // Leave phase — visitor may replace the node.
  if (visitor.leave) {
    const replacement = visitor.leave(current, parent);
    if (replacement !== undefined) {
      current = replacement;
    }
  }

  return current;
}

/**
 * Find all nodes matching a rule name (depth-first order).
 */
export function findNodes(node: ASTNode, ruleName: string): ASTNode[] {
  const results: ASTNode[] = [];
  walkAST(node, {
    enter(n) {
      if (n.ruleName === ruleName) results.push(n);
    },
  });
  return results;
}

/**
 * Collect all tokens in depth-first order, optionally filtered by type.
 */
export function collectTokens(node: ASTNode, type?: string): Token[] {
  const results: Token[] = [];
  function walk(n: ASTNode): void {
    for (const child of n.children) {
      if (isASTNode(child)) {
        walk(child);
      } else {
        if (type === undefined || child.type === type) {
          results.push(child);
        }
      }
    }
  }
  walk(node);
  return results;
}
