/**
 * token-classifier.ts — Token classification DFA for argv tokens.
 *
 * === What is Token Classification? ===
 *
 * Before the parser can process argv, it needs to know what kind of token
 * each string is. Is "-l" a short flag? A stacked sequence like "-lah"?
 * Or is "-classpath" a single-dash-long flag? The classifier answers these
 * questions by walking each token character-by-character.
 *
 * This module implements §5 of the spec: the Token Classification DFA and
 * the longest-match-first disambiguation rules.
 *
 * === Token Types ===
 *
 * The classifier emits one of these typed events for each token:
 *
 * ```
 * "--"              → END_OF_FLAGS
 * "--name"          → LONG_FLAG("name")
 * "--name=value"    → LONG_FLAG_WITH_VALUE("name", "value")
 * "-classpath"      → SINGLE_DASH_LONG("classpath")   (longest-match)
 * "-x"              → SHORT_FLAG("x")
 * "-xVAL"           → SHORT_FLAG_WITH_VALUE("x", "VAL")  (non-boolean, inline val)
 * "-lah"            → STACKED_FLAGS(["l","a","h"])    (all boolean)
 * "hello"           → POSITIONAL("hello")
 * "-"               → POSITIONAL("-")                  (stdin sentinel)
 * "-xyz"            → unknown → UNKNOWN_FLAG("-xyz")
 * ```
 *
 * === Longest-match-first (§5.2) ===
 *
 * When a token starts with a single `-` followed by multiple chars, the
 * rules are applied in priority order:
 *
 * 1. Does the substring after `-` exactly match a `single_dash_long` flag? → SINGLE_DASH_LONG
 * 2. Does `token[1]` match a declared short flag? → SHORT_FLAG or SHORT_FLAG_WITH_VALUE
 * 3. Is the entire token a sequence of valid boolean short flags? → STACKED_FLAGS
 * 4. No match → UNKNOWN_FLAG
 *
 * This ensures `-classpath` is never mistakenly decomposed as stacked short flags.
 *
 * @module token-classifier
 */

import type { FlagDef } from "./types.js";

// ---------------------------------------------------------------------------
// Token event types
// ---------------------------------------------------------------------------

/** Token was exactly "--" — all subsequent tokens are positional. */
export interface EndOfFlagsToken {
  type: "END_OF_FLAGS";
}

/** Token was "--name" (no equals sign). */
export interface LongFlagToken {
  type: "LONG_FLAG";
  name: string;
}

/** Token was "--name=value". */
export interface LongFlagWithValueToken {
  type: "LONG_FLAG_WITH_VALUE";
  name: string;
  value: string;
}

/** Token matched a `single_dash_long` flag. */
export interface SingleDashLongToken {
  type: "SINGLE_DASH_LONG";
  name: string;
}

/** Token was "-x" where x is a declared short flag. */
export interface ShortFlagToken {
  type: "SHORT_FLAG";
  char: string;
}

/**
 * Token was "-xVALUE" where x is a non-boolean short flag.
 * The value is the remainder of the token after the flag character.
 */
export interface ShortFlagWithValueToken {
  type: "SHORT_FLAG_WITH_VALUE";
  char: string;
  value: string;
}

/**
 * Token was a stack of short flags, such as "-lah" or "-xfa.tar".
 *
 * Every entry of `chars` is a declared short flag. When the last of them takes
 * a value and text followed it in the same token, that text is `value`.
 */
export interface StackedFlagsToken {
  type: "STACKED_FLAGS";
  chars: string[];
  /** The attached value of the last flag in `chars`, if the token had one. */
  value?: string;
}

/** Token was a positional value (doesn't start with -, or is exactly "-"). */
export interface PositionalToken {
  type: "POSITIONAL";
  value: string;
}

/** Token started with - but matched no known flag. */
export interface UnknownFlagToken {
  type: "UNKNOWN_FLAG";
  raw: string;
}

/**
 * Union of all token event types.
 *
 * The parser pattern-matches on the `type` discriminant to drive the
 * modal state machine.
 */
export type TokenEvent =
  | EndOfFlagsToken
  | LongFlagToken
  | LongFlagWithValueToken
  | SingleDashLongToken
  | ShortFlagToken
  | ShortFlagWithValueToken
  | StackedFlagsToken
  | PositionalToken
  | UnknownFlagToken;

/**
 * Must this flag be given a value? Booleans and counts never take one, and a
 * flag with default_when_present can do without.
 */
function needsValue(flag: FlagDef): boolean {
  return (
    flag.type !== "boolean" &&
    flag.type !== "count" &&
    flag.defaultWhenPresent === undefined
  );
}

// ---------------------------------------------------------------------------
// TokenClassifier
// ---------------------------------------------------------------------------

/**
 * Classifies a single argv token into a typed event.
 *
 * Constructed with the active flags for the current command scope. Call
 * `classify(token)` for each token in the re-walked argv.
 *
 * The classifier is stateless: each call to `classify()` is independent.
 * The state machine (in parser.ts) tracks parse mode across tokens.
 *
 * @example
 * ```typescript
 * const classifier = new TokenClassifier(activeFlags);
 * classifier.classify("--output"); // { type: "LONG_FLAG", name: "output" }
 * classifier.classify("-lah");     // { type: "STACKED_FLAGS", chars: ["l","a","h"] }
 * classifier.classify("foo.txt");  // { type: "POSITIONAL", value: "foo.txt" }
 * ```
 */
export class TokenClassifier {
  // --- Lookup maps for O(1) flag lookups ---
  //
  // We precompute three maps from the active flags so classify() is fast.
  // Each map key is the flag identifier (the chars after the dash prefix).

  /** Map from short char to FlagDef. */
  private readonly _shortMap: Map<string, FlagDef>;
  /** Map from long name to FlagDef. */
  private readonly _longMap: Map<string, FlagDef>;
  /** Map from single_dash_long name to FlagDef. */
  private readonly _sdlMap: Map<string, FlagDef>;

  constructor(activeFlags: FlagDef[]) {
    this._shortMap = new Map();
    this._longMap = new Map();
    this._sdlMap = new Map();

    for (const flag of activeFlags) {
      if (flag.short !== undefined && !this._shortMap.has(flag.short)) {
        this._shortMap.set(flag.short, flag);
      }
      // The canonical long name and its aliases all resolve to this flag.
      for (const name of [flag.long, ...(flag.longAliases ?? [])]) {
        if (name !== undefined && !this._longMap.has(name)) {
          this._longMap.set(name, flag);
        }
      }
      if (flag.singleDashLong !== undefined && !this._sdlMap.has(flag.singleDashLong)) {
        this._sdlMap.set(flag.singleDashLong, flag);
      }
    }
  }

  /**
   * Classify a single argv token and return the appropriate TokenEvent.
   *
   * Algorithm (see §5 of the spec):
   *
   * 1. Exactly "--"? → END_OF_FLAGS
   * 2. Starts with "--"?
   *    a. Contains "="? → LONG_FLAG_WITH_VALUE
   *    b. Otherwise → LONG_FLAG
   * 3. Exactly "-"? → POSITIONAL("-")
   * 4. Starts with "-" (and length > 1)?
   *    Apply longest-match-first (§5.2):
   *    a. Single_dash_long exact match → SINGLE_DASH_LONG
   *    b. First char is a known short flag:
   *       - alone → SHORT_FLAG
   *       - needs a value, with text after it → SHORT_FLAG_WITH_VALUE
   *    c. Otherwise a stack of declared short flags → STACKED_FLAGS, with
   *       `value` when a flag that needs one has text after it
   *    d. None of the above → UNKNOWN_FLAG
   * 5. Anything else → POSITIONAL
   */
  classify(token: string): TokenEvent {
    // Case 1: End-of-flags sentinel
    if (token === "--") {
      return { type: "END_OF_FLAGS" };
    }

    // Case 2: Long flags (start with "--")
    if (token.startsWith("--")) {
      const rest = token.slice(2);
      const eqIdx = rest.indexOf("=");
      if (eqIdx !== -1) {
        // "--name=value"
        return {
          type: "LONG_FLAG_WITH_VALUE",
          name: rest.slice(0, eqIdx),
          value: rest.slice(eqIdx + 1),
        };
      }
      // "--name"
      return { type: "LONG_FLAG", name: rest };
    }

    // Case 3: Lone "-" = stdin/stdout positional
    if (token === "-") {
      return { type: "POSITIONAL", value: "-" };
    }

    // Case 4: Single-dash tokens
    if (token.startsWith("-") && token.length > 1) {
      return this._classifySingleDash(token);
    }

    // Case 5: Everything else is positional
    return { type: "POSITIONAL", value: token };
  }

  /**
   * Classify a token that starts with a single dash (not "--").
   *
   * Implements the longest-match-first disambiguation from §5.2.
   */
  private _classifySingleDash(token: string): TokenEvent {
    const rest = token.slice(1); // everything after the "-"

    // Rule 1: exact single_dash_long match (longest-match-first)
    //
    // "-classpath" vs "-c" (short flag 'c'): Rule 1 fires first.
    // We check every possible single_dash_long prefix, sorted by length
    // descending so the longest match wins. For an exact-match system,
    // we check the full rest string.
    if (this._sdlMap.has(rest)) {
      return { type: "SINGLE_DASH_LONG", name: rest };
    }

    // Rule 2: the first character is a short flag that takes a value and is
    // alone, or has its value attached ("-n20"). A flag with
    // default_when_present is not of this kind: it takes no attached value.
    const firstChar = rest[0];
    const firstFlag = this._shortMap.get(firstChar);
    if (firstFlag !== undefined) {
      if (rest.length === 1) {
        return { type: "SHORT_FLAG", char: firstChar };
      }
      if (needsValue(firstFlag)) {
        return { type: "SHORT_FLAG_WITH_VALUE", char: firstChar, value: rest.slice(1) };
      }
    }

    // Rule 3: a stack of flags.
    return this._classifyStack(token);
  }

  /**
   * Read a stack left to right. Each character must be a declared short flag:
   *
   *     -v v v      boolean and count flags take nothing, so the stack goes on
   *     -c v        an optional-value flag (default_when_present) that is not
   *                 last takes its default, so the stack goes on
   *     -v m foo    a flag that needs a value takes the whole rest of the
   *                 token; with nothing left, it takes the next argument
   *
   * An unknown character makes the whole token unknown.
   */
  private _classifyStack(token: string): TokenEvent {
    const chars: string[] = [];

    for (let i = 1; i < token.length; i++) {
      const flag = this._shortMap.get(token[i]);
      if (flag === undefined) {
        return { type: "UNKNOWN_FLAG", raw: token };
      }
      chars.push(token[i]);

      if (needsValue(flag) && i + 1 < token.length) {
        return { type: "STACKED_FLAGS", chars, value: token.slice(i + 1) };
      }
    }

    return { type: "STACKED_FLAGS", chars };
  }

  /**
   * Look up a FlagDef by its long flag name.
   * Returns undefined if no such flag is active.
   */
  lookupByLong(name: string): FlagDef | undefined {
    return this._longMap.get(name);
  }

  /**
   * Look up a FlagDef by its short flag character.
   */
  lookupByShort(char: string): FlagDef | undefined {
    return this._shortMap.get(char);
  }

  /**
   * Look up a FlagDef by its single_dash_long name.
   */
  lookupBySingleDashLong(name: string): FlagDef | undefined {
    return this._sdlMap.get(name);
  }
}
