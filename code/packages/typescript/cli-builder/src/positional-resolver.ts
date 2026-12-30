/**
 * positional-resolver.ts — Assign positional tokens to argument slots.
 *
 * === The Positional Resolution Problem ===
 *
 * After Phase 2 (scanning), we have a flat list of positional tokens —
 * every token that wasn't a flag or subcommand name. The resolver's job
 * is to assign them to the named argument slots defined by the spec.
 *
 * For simple tools like `head`, this is trivial: one arg slot, one token.
 * For `cp`, it's trickier: any number of SOURCE files, then exactly one
 * DEST. The variadic SOURCE must consume everything except the last token.
 *
 * === The Algorithm (§6.4.1) ===
 *
 * Case 1 — No variadic argument:
 *   Consume tokens left-to-right, one per arg slot. Too few tokens = missing
 *   required argument errors. Too many = too_many_arguments error.
 *
 * Case 2 — One variadic argument:
 *   Partition the token list into three segments:
 *   - LEADING: tokens consumed by arg slots before the variadic
 *   - VARIADIC: tokens consumed by the variadic arg itself
 *   - TRAILING: tokens consumed from the end by arg slots after the variadic
 *
 *   Example: cp SOURCE... DEST
 *     tokens = ["a.txt", "b.txt", "c.txt", "/dest/"]
 *     leading  = [] (variadic is first)
 *     trailing = ["/dest/"]  (DEST is after variadic)
 *     variadic = ["a.txt", "b.txt", "c.txt"]
 *
 * === Last-wins algorithm ===
 *
 * The term "last-wins" refers to the trailing args consuming from the END
 * of the token list. This is what makes `cp src1 src2 dest` work correctly:
 * the DEST slot "wins" the last token, and SOURCE gets everything else.
 *
 * @module positional-resolver
 */

import type { ArgDef, PathKind, PathKindFn } from "./types.js";
import type { ParseError } from "./errors.js";

// ---------------------------------------------------------------------------
// Value coercion
// ---------------------------------------------------------------------------

/**
 * What a number looks like when a person types it: decimal digits, and for a
 * float an optional point and exponent.
 *
 * `Number()` on its own is far more generous. It reads "" and "  " as 0,
 * "0x10" as 16 and "Infinity" as a number, so the text is checked first.
 *
 *     integer   [+-] digits                               -5  +5  007
 *     float     [+-] digits [. [digits]] [e [+-] digits]  2.  1e3
 *               [+-] . digits [e [+-] digits]             .5
 *
 * The patterns are written here, never built from a spec or an argument.
 */
const DECIMAL_INTEGER = /^[+-]?[0-9]+$/;
const DECIMAL_FLOAT = /^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$/;

/**
 * Judge a `file` or `directory` value by asking the injected function. With
 * no function the value is refused: a check that could not be made must not
 * read as a check that passed.
 *
 * | pathKind says | type "file" | type "directory" |
 * |---------------|-------------|------------------|
 * | "file"        | accepted    | not a directory  |
 * | "directory"   | not a file  | accepted         |
 * | "other"       | not a file  | not a directory  |
 * | "missing"     | not found   | not found        |
 */
function checkPath(
  raw: string,
  wanted: "file" | "directory",
  argId: string,
  context: string[],
  pathKind: PathKindFn | undefined,
): { value: unknown } | { error: ParseError } {
  const refuse = (errorType: string, message: string) => ({
    error: { errorType, message, value: raw, context },
  });
  const noun = wanted === "file" ? "File" : "Directory";
  const notFound = () =>
    refuse(
      "invalid_value",
      `${noun} not found or not accessible (for argument "${argId}")`,
    );

  // The empty string names nothing, so there is nothing to ask about.
  if (raw.length === 0) return notFound();
  if (pathKind === undefined) {
    return refuse(
      "path_check_unavailable",
      `Cannot check the ${wanted} for "${argId}": no pathKind function was provided`,
    );
  }

  let kind: PathKind;
  try {
    kind = pathKind(raw);
  } catch {
    kind = "missing"; // the exception text goes nowhere (CWE-209)
  }
  if (kind === wanted) return { value: raw };
  if (kind === "missing") return notFound();
  return refuse("invalid_value", `The value for argument "${argId}" is not a ${wanted}`);
}

/** How much of an enum's values a message lists. */
const MAX_ENUM_LIST = 200;

/**
 * The allowed values of an enum for a message: "json, csv, table". A spec may
 * have 64 values of 1024 bytes, and one command line many bad ones, so the
 * list stops at `MAX_ENUM_LIST` characters and says how many there are. It
 * never joins more than it shows.
 */
function enumList(values: string[]): string {
  let list = "";
  for (const value of values) {
    const next = list ? `${list}, ${value}` : value;
    if (next.length > MAX_ENUM_LIST) {
      return `${next.slice(0, MAX_ENUM_LIST)}... (${values.length} values)`;
    }
    list = next;
  }
  return list;
}

/**
 * Coerce a string token to the native type specified by `type`.
 *
 * Returns the coerced value, or a ParseError if coercion fails.
 *
 * `file` and `directory` values are judged by the injected `pathKind`; this
 * module has no file system access of its own.
 */
export function coerceValue(
  raw: string,
  type: string,
  argId: string,
  context: string[],
  enumValues: string[] = [],
  pathKind?: PathKindFn,
): { value: unknown } | { error: ParseError } {
  switch (type) {
    case "boolean":
      // Booleans are set by flag presence, not by positional values.
      // If we somehow end up here, treat as a raw string.
      return { value: raw };

    case "count":
      // Count flags are set by flag presence (like booleans), not by
      // positional values. If we somehow end up here, treat as raw string.
      return { value: raw };

    case "string":
      if (raw.length === 0) {
        return {
          error: {
            errorType: "invalid_value",
            message: `Value for "${argId}" must be a non-empty string`,
            context,
          },
        };
      }
      return { value: raw };

    case "integer": {
      if (!DECIMAL_INTEGER.test(raw)) {
        return {
          error: {
            errorType: "invalid_value",
            message: `Invalid integer for "${argId}"`,
            value: raw,
            context,
          },
        };
      }
      const n = Number(raw);
      // v1.1: int64 range validation.
      //
      // JavaScript's Number type uses IEEE 754 double-precision floats,
      // which can only represent integers exactly up to 2^53 - 1 (and
      // down to -(2^53 - 1)). Beyond this range, integers lose precision:
      // e.g., 2^53 + 1 === 2^53 in JavaScript.
      //
      // Number.MAX_SAFE_INTEGER = 9007199254740991 (2^53 - 1)
      // Number.MIN_SAFE_INTEGER = -9007199254740991 (-(2^53 - 1))
      //
      // Values outside this range silently lose precision, which is a
      // correctness hazard for IDs, timestamps, and large counters.
      // We reject them at parse time with a clear error.
      if (n > Number.MAX_SAFE_INTEGER || n < Number.MIN_SAFE_INTEGER) {
        return {
          error: {
            errorType: "invalid_value",
            message: `Integer value for "${argId}" is outside the safe range (${Number.MIN_SAFE_INTEGER} to ${Number.MAX_SAFE_INTEGER})`,
            value: raw,
            context,
          },
        };
      }
      return { value: n };
    }

    case "float": {
      // A value too large for a double ("1e999") becomes Infinity: refused.
      const f = DECIMAL_FLOAT.test(raw) ? Number(raw) : NaN;
      if (!Number.isFinite(f)) {
        return {
          error: {
            errorType: "invalid_value",
            message: `Invalid float for "${argId}"`,
            value: raw,
            context,
          },
        };
      }
      return { value: f };
    }

    case "path":
      // Syntactically valid path — we accept any non-empty string.
      // The "-" sentinel for stdin is also valid.
      if (raw.length === 0) {
        return {
          error: {
            errorType: "invalid_value",
            message: `Path value for "${argId}" must be non-empty`,
            context,
          },
        };
      }
      return { value: raw };

    case "file":
    case "directory":
      return checkPath(raw, type, argId, context, pathKind);

    case "enum":
      if (!enumValues.includes(raw)) {
        return {
          error: {
            errorType: "invalid_enum_value",
            message: `Invalid value for "${argId}". Must be one of: ${enumList(enumValues)}`,
            value: raw,
            context,
          },
        };
      }
      return { value: raw };

    default:
      return { value: raw };
  }
}

// ---------------------------------------------------------------------------
// PositionalResolver
// ---------------------------------------------------------------------------

/**
 * Was the flag given? Absent, `false`, `null` and an empty list all mean no.
 * Only the object's own keys count: see the note on reserved names above.
 */
function isFlagSupplied(parsedFlags: Record<string, unknown>, id: string): boolean {
  if (!Object.hasOwn(parsedFlags, id)) return false;
  const val = parsedFlags[id];
  if (Array.isArray(val)) return val.length > 0;
  return val !== undefined && val !== false && val !== null;
}

/**
 * Resolves a flat list of positional tokens into named argument slots.
 *
 * Implements the §6.4.1 partitioning algorithm with "last-wins" for
 * trailing non-variadic arguments after a variadic one.
 *
 * @example
 * ```typescript
 * // cp SOURCE... DEST
 * const resolver = new PositionalResolver(cpArgDefs);
 * const result = resolver.resolve(["a.txt", "b.txt", "/tmp/"], {});
 * // { source: ["a.txt", "b.txt"], dest: "/tmp/" }
 * ```
 */
export class PositionalResolver {
  private readonly _argDefs: ArgDef[];
  private readonly _pathKind: PathKindFn | undefined;
  private readonly _maxErrors: number;

  /**
   * @param options.maxErrors - Stop judging variadic values once this many
   *   errors exist. There is no limit without it.
   */
  constructor(
    argDefs: ArgDef[],
    options: { pathKind?: PathKindFn; maxErrors?: number } = {},
  ) {
    this._argDefs = argDefs;
    this._pathKind = options.pathKind;
    this._maxErrors = options.maxErrors ?? Infinity;
  }

  /**
   * Assign tokens to argument slots. Returns a plain object mapping
   * argument IDs to coerced values, and a list of any validation errors.
   *
   * @param tokens - The positional tokens collected during scanning.
   * @param parsedFlags - The flags already parsed (used for required_unless_flag).
   * @param context - The command path for error messages.
   */
  resolve(
    tokens: string[],
    parsedFlags: Record<string, unknown>,
    context: string[],
  ): { result: Record<string, unknown>; errors: ParseError[] } {
    // A Map, not `{}`: an argument id is data from a spec, and on a plain
    // object "__proto__" would set the prototype instead of storing a value.
    const result = new Map<string, unknown>();
    const errors: ParseError[] = [];

    // An argument whose required_unless_flag is satisfied takes no positional
    // token at all (`grep -e PATTERN FILE`): the flag already supplied it. It
    // gets its default, and only the remaining slots are assigned.
    const argDefs: ArgDef[] = [];
    for (const def of this._argDefs) {
      if (def.requiredUnlessFlag.some((fid) => isFlagSupplied(parsedFlags, fid))) {
        result.set(def.id, def.default);
      } else {
        argDefs.push(def);
      }
    }

    // Find the variadic argument (if any)
    const variadicIdx = argDefs.findIndex((a) => a.variadic);

    if (variadicIdx === -1) {
      // No variadic: one-to-one assignment in order
      this._resolveNonVariadic(tokens, argDefs, context, result, errors);
    } else {
      // Has a variadic: partition around it
      this._resolveWithVariadic(tokens, argDefs, variadicIdx, context, result, errors);
    }

    // Object.fromEntries defines own properties, whatever the key is called.
    return { result: Object.fromEntries(result), errors };
  }

  /** Handle the simple case: no variadic argument. */
  private _resolveNonVariadic(
    tokens: string[],
    argDefs: ArgDef[],
    context: string[],
    result: Map<string, unknown>,
    errors: ParseError[],
  ): void {
    for (let i = 0; i < argDefs.length; i++) {
      const def = argDefs[i];
      if (i < tokens.length) {
        const coerced = coerceValue(
          tokens[i],
          def.type,
          def.id,
          context,
          def.enumValues,
          this._pathKind,
        );
        if ("error" in coerced) {
          errors.push(coerced.error);
        } else {
          result.set(def.id, coerced.value);
        }
      } else {
        // No token for this slot
        if (def.required) {
          errors.push({
            errorType: "missing_required_argument",
            message: `Missing required argument: <${def.display_name}>`,
            context,
          });
        } else {
          // Use default value
          result.set(def.id, def.default);
        }
      }
    }

    // Too many tokens?
    if (tokens.length > argDefs.length) {
      errors.push({
        errorType: "too_many_arguments",
        message: `Expected at most ${argDefs.length} argument(s), got ${tokens.length}`,
        context,
      });
    }
  }

  /** Handle the variadic case: partition tokens into leading/variadic/trailing. */
  private _resolveWithVariadic(
    tokens: string[],
    argDefs: ArgDef[],
    variadicIdx: number,
    context: string[],
    result: Map<string, unknown>,
    errors: ParseError[],
  ): void {
    const leadingDefs = argDefs.slice(0, variadicIdx);
    const variadicDef = argDefs[variadicIdx];
    const trailingDefs = argDefs.slice(variadicIdx + 1);

    // Assign leading arguments
    for (let i = 0; i < leadingDefs.length; i++) {
      const def = leadingDefs[i];
      if (i < tokens.length) {
        const coerced = coerceValue(
          tokens[i],
          def.type,
          def.id,
          context,
          def.enumValues,
          this._pathKind,
        );
        if ("error" in coerced) {
          errors.push(coerced.error);
        } else {
          result.set(def.id, coerced.value);
        }
      } else {
        if (def.required) {
          errors.push({
            errorType: "missing_required_argument",
            message: `Missing required argument: <${def.display_name}>`,
            context,
          });
        } else {
          result.set(def.id, def.default);
        }
      }
    }

    // Compute how many tokens are available after leading args
    const remainingTokens = tokens.slice(leadingDefs.length);

    // Determine how many tokens to reserve for trailing args.
    // We use "last-wins": trailing args take from the end of remainingTokens.
    // However, if there aren't enough tokens for both the variadic minimum AND
    // the trailing args, we prioritize giving the variadic its minimum (so the
    // trailing args report missing_required_argument rather than stealing tokens
    // that the variadic needs).
    //
    // Example: cp SOURCE... DEST with 1 token ["a.txt"]
    //   trailingStart = 1 - 1 = 0, variadicMin = 1
    //   1 < 1 + 1 → shortage: give SOURCE its 1 token, DEST is missing
    //
    // Example: cp SOURCE... DEST with 2 tokens ["a.txt", "/tmp/"]
    //   trailingStart = 2 - 1 = 1, variadicMin = 1
    //   2 >= 1 + 1 → no shortage: DEST gets last token, SOURCE gets first
    const rawTrailingStart = remainingTokens.length - trailingDefs.length;
    const hasShortage =
      trailingDefs.length > 0 &&
      remainingTokens.length < trailingDefs.length + variadicDef.variadicMin;

    // When there's a shortage, give variadic its minimum and trailing gets nothing.
    const trailingStart = hasShortage ? remainingTokens.length : rawTrailingStart;

    for (let i = 0; i < trailingDefs.length; i++) {
      const def = trailingDefs[i];
      const tokenIdx = trailingStart + i;
      if (tokenIdx >= 0 && tokenIdx < remainingTokens.length) {
        const coerced = coerceValue(
          remainingTokens[tokenIdx],
          def.type,
          def.id,
          context,
          def.enumValues,
          this._pathKind,
        );
        if ("error" in coerced) {
          errors.push(coerced.error);
        } else {
          result.set(def.id, coerced.value);
        }
      } else {
        if (def.required) {
          errors.push({
            errorType: "missing_required_argument",
            message: `Missing required argument: <${def.display_name}>`,
            context,
          });
        } else {
          result.set(def.id, def.default);
        }
      }
    }

    // Variadic gets everything between leading and trailing.
    // Use rawTrailingStart (not adjusted trailingStart) so variadic gets the
    // correct slice when there's no shortage.
    const variadicEndIdx = hasShortage ? remainingTokens.length : rawTrailingStart;
    const variadicTokens = remainingTokens.slice(
      0,
      Math.max(0, variadicEndIdx),
    );
    const count = variadicTokens.length;

    // Validate variadic_min and variadic_max
    if (count < variadicDef.variadicMin) {
      errors.push({
        errorType: "too_few_arguments",
        message: `Expected at least ${variadicDef.variadicMin} <${variadicDef.display_name}>, got ${count}`,
        context,
      });
    } else if (
      variadicDef.variadicMax !== null &&
      count > variadicDef.variadicMax
    ) {
      errors.push({
        errorType: "too_many_arguments",
        message: `Expected at most ${variadicDef.variadicMax} <${variadicDef.display_name}>, got ${count}`,
        context,
      });
    }

    // Coerce and assign variadic values
    const coercedVariadic: unknown[] = [];
    for (const tok of variadicTokens) {
      // Once the list is full the parse has failed, and more values could
      // only add errors that nobody will see (CWE-400).
      if (errors.length >= this._maxErrors) break;
      const coerced = coerceValue(
        tok,
        variadicDef.type,
        variadicDef.id,
        context,
        variadicDef.enumValues,
        this._pathKind,
      );
      if ("error" in coerced) {
        errors.push(coerced.error);
      } else {
        coercedVariadic.push(coerced.value);
      }
    }

    // Apply default for variadic if no tokens (and no error)
    if (coercedVariadic.length === 0 && !errors.some(e => e.errorType === "too_few_arguments")) {
      const fallback = variadicDef.default;
      const values = Array.isArray(fallback) ? fallback.slice() : (fallback === null ? [] : [fallback]);
      result.set(variadicDef.id, values);
    } else {
      result.set(variadicDef.id, coercedVariadic);
    }
  }
}
