/**
 * parser.ts — The main CLI argument parser.
 *
 * === How the Parser Works ===
 *
 * §6 of the spec describes three phases. Here the first two are **one pass**:
 *
 * **Phases 1 and 2 — Scanning and routing (Modal State Machine)**
 *
 *   Read argv once, left to right. Every argument gets exactly one meaning: a
 *   flag, a flag's value, a command name, a positional, or `--`. The
 *   TokenClassifier classifies each token with the flags of the scope where it
 *   stands; when a command name is met (before the first positional), the
 *   scope grows and a new classifier is built.
 *
 *   Why one pass? With two, a routing pass and a scanning pass each had to
 *   guess which arguments were flag values, and when they disagreed `-vm sub`
 *   used "sub" twice: as the value of `-m` and as a command.
 *
 *   The parse mode switches between SCANNING, FLAG_VALUE, and END_OF_FLAGS:
 *
 *   - SCANNING: normal mode — classify and handle each token
 *   - FLAG_VALUE: the previous token was a non-boolean flag; this token is its value
 *   - END_OF_FLAGS: saw "--"; all remaining tokens are positional
 *
 *   --version returns at once. --help is remembered and returned at the end,
 *   so that it describes the command named anywhere on the line.
 *
 * **Phase 3 — Validation**
 *
 *   6.4.1: Positional argument resolution (via PositionalResolver)
 *   6.4.2: Flag constraint validation (via FlagValidator)
 *
 *   All errors are collected and thrown together as `ParseErrors`.
 *
 * === How the Modal State Machine Is Used ===
 *
 * We use ModalStateMachine from @coding-adventures/state-machine to track the
 * parse mode. The three parse modes are:
 *   - "SCANNING": looking for flags and positionals
 *   - "FLAG_VALUE": next token is a value for a pending flag
 *   - "END_OF_FLAGS": all remaining tokens are positional (after seeing "--")
 *
 * Mode transitions:
 *   - SCANNING + non-boolean flag → FLAG_VALUE
 *   - FLAG_VALUE + (any token) → SCANNING
 *   - SCANNING + "--" → END_OF_FLAGS
 *   - SCANNING + POSIX positional → END_OF_FLAGS
 *
 * @module parser
 */

import { ModalStateMachine, DFA, transitionKey } from "@coding-adventures/state-machine";
import { SpecLoader } from "./spec-loader.js";
import { TokenClassifier } from "./token-classifier.js";
import type { StackedFlagsToken } from "./token-classifier.js";
import { PositionalResolver, coerceValue } from "./positional-resolver.js";
import { FlagValidator } from "./flag-validator.js";
import { BUILTIN_HELP, BUILTIN_VERSION, HelpGenerator } from "./help-generator.js";
import { ParseErrors } from "./errors.js";
import { resolveLimits, utf8Length } from "./limits.js";
import type { Limits } from "./limits.js";
import { escapeText, quoteTyped } from "./text-safety.js";
import type { ParseError } from "./errors.js";
import type {
  CliSpec,
  CommandDef,
  FlagDef,
  PathKindFn,
  ParserResult,
  ParseResult,
  HelpResult,
  VersionResult,
} from "./types.js";

// ---------------------------------------------------------------------------
// Fuzzy matching helper (Levenshtein distance)
// ---------------------------------------------------------------------------

/**
 * Compute the Levenshtein edit distance between two strings.
 *
 * Used for fuzzy suggestions in unknown_command and unknown_flag errors (§8.3).
 * If the closest match has distance ≤ 2, it is offered as a suggestion.
 *
 * The standard dynamic programming algorithm runs in O(m*n) where m and n
 * are the lengths of the two strings. For short CLI token lengths (< 50 chars),
 * this is essentially O(1) in practice.
 */
function levenshtein(a: string, b: string): number {
  const m = a.length;
  const n = b.length;
  // Create a (m+1) x (n+1) matrix. We use a flat array for cache efficiency.
  const dp: number[] = Array.from({ length: (m + 1) * (n + 1) }, () => 0);
  const idx = (i: number, j: number) => i * (n + 1) + j;

  for (let i = 0; i <= m; i++) dp[idx(i, 0)] = i;
  for (let j = 0; j <= n; j++) dp[idx(0, j)] = j;

  for (let i = 1; i <= m; i++) {
    for (let j = 1; j <= n; j++) {
      if (a[i - 1] === b[j - 1]) {
        dp[idx(i, j)] = dp[idx(i - 1, j - 1)];
      } else {
        dp[idx(i, j)] =
          1 + Math.min(dp[idx(i - 1, j)], dp[idx(i, j - 1)], dp[idx(i - 1, j - 1)]);
      }
    }
  }
  return dp[idx(m, n)];
}

/**
 * Return the best fuzzy suggestion from `candidates` for `target`,
 * or undefined if no match has distance ≤ 2.
 *
 * The work is bounded however long the token or the list is: a long token is
 * not compared at all, only the first `maxSuggestionCandidates` names are
 * looked at, and a name whose length differs by more than 2 cannot be within
 * distance 2, so its table is never built. `charge` hears the size of every
 * table that is built, which is how the tests count the work.
 */
function bestMatch(
  target: string,
  candidates: string[],
  limits: Readonly<Limits>,
  charge: ((cells: number) => void) | undefined,
): string | undefined {
  let best: string | undefined;
  let bestDist = 3; // threshold: only suggest if distance ≤ 2
  if (target.length > limits.maxSuggestionBytes) return best;

  for (const cand of candidates.slice(0, limits.maxSuggestionCandidates)) {
    if (cand.length > limits.maxSuggestionBytes) continue;
    if (Math.abs(cand.length - target.length) >= bestDist) continue;
    charge?.((target.length + 1) * (cand.length + 1));
    const dist = levenshtein(target, cand);
    if (dist < bestDist) {
      bestDist = dist;
      best = cand;
    }
  }

  return best;
}

/** `text` up to its first "=", where a typed name ends and a value begins. */
function beforeEquals(text: string): string {
  const at = text.indexOf("=");
  return at === -1 ? text : text.slice(0, at);
}

// ---------------------------------------------------------------------------
// The bounded list of diagnostics
// ---------------------------------------------------------------------------

/**
 * Parse errors, up to a maximum. A command line of thousands of bad arguments
 * reports the first few and says that there were more.
 */
class Diagnostics {
  readonly list: ParseError[] = [];
  truncated = false;
  private readonly _max: number;

  constructor(max: number) {
    this._max = max;
  }

  /** True when another error would be dropped, so need not be worked out. */
  get full(): boolean {
    return this.list.length >= this._max;
  }

  get length(): number {
    return this.list.length;
  }

  push(error: ParseError): void {
    if (this.full) this.truncated = true;
    else this.list.push(error);
  }
}

/**
 * Refuse a command line that is too long to work on, before any of it is
 * read. One error, of type "argv_limit_exceeded".
 */
function checkArgvLimits(args: string[], limits: Readonly<Limits>, program: string): void {
  const refuse = (message: string): never => {
    throw new ParseErrors([
      { errorType: "argv_limit_exceeded", message, context: [program] },
    ]);
  };
  if (args.length > limits.maxArgs) {
    refuse(`Too many arguments: more than ${limits.maxArgs}`);
  }
  let total = 0;
  for (const arg of args) {
    const bytes = utf8Length(arg, limits.maxArgBytes);
    if (bytes > limits.maxArgBytes) {
      refuse(`An argument is longer than ${limits.maxArgBytes} bytes`);
    }
    total += bytes;
    if (total > limits.maxArgvBytes) {
      refuse(`The arguments are longer than ${limits.maxArgvBytes} bytes in all`);
    }
  }
}

// ---------------------------------------------------------------------------
// Parse mode state machine construction
// ---------------------------------------------------------------------------

/**
 * Build the modal state machine for parse mode tracking.
 *
 * States: SCANNING, FLAG_VALUE, END_OF_FLAGS
 * Transitions:
 *   SCANNING    + "to_flag_value"  → FLAG_VALUE
 *   SCANNING    + "to_end_of_flags"→ END_OF_FLAGS
 *   FLAG_VALUE  + "to_scanning"    → SCANNING
 *   END_OF_FLAGS: no transitions (terminal)
 *
 * Each mode is a trivial single-state DFA that accepts everything.
 */
function buildParseModeMachine(): ModalStateMachine {
  const modes = ["SCANNING", "FLAG_VALUE", "END_OF_FLAGS"] as const;

  const makeSingleStateDfa = (stateName: string) =>
    new DFA(
      new Set([stateName]),
      new Set(["tick"]),
      new Map([[transitionKey(stateName, "tick"), stateName]]),
      stateName,
      new Set([stateName]),
    );

  const modeMap = new Map(modes.map((m) => [m, makeSingleStateDfa(m)]));

  return new ModalStateMachine(
    modeMap,
    new Map([
      [transitionKey("SCANNING", "to_flag_value"), "FLAG_VALUE"],
      [transitionKey("SCANNING", "to_end_of_flags"), "END_OF_FLAGS"],
      [transitionKey("FLAG_VALUE", "to_scanning"), "SCANNING"],
      // END_OF_FLAGS is terminal — no transitions out
    ]),
    "SCANNING",
  );
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/** What the composer hands to a parser besides the spec and the arguments. */
export interface ParserOptions {
  /**
   * Judges `file` and `directory` values. Without it such a value is refused
   * with `path_check_unavailable`.
   */
  pathKind?: PathKindFn;
  /** Overrides of the defaults in limits.ts. */
  limits?: Partial<Limits>;
  /**
   * Told the size of every edit-distance table built for a suggestion. For
   * measuring the parser's work; it does not change the result.
   */
  onSuggestionWork?: (cells: number) => void;
}

/**
 * The main CLI argument parser.
 *
 * Takes a loaded spec (or a `SpecLoader` over the spec's text), then parses an
 * argv array through the three-phase algorithm. Returns a `ParserResult`, or
 * throws `ParseErrors` if the invocation is invalid, or `SpecError` if the
 * spec itself is bad. It reads no file and asks the operating system nothing;
 * the path-taking `Parser` in `api.host.ts` is this class plus the adapters.
 *
 * @example
 * ```typescript
 * const parser = new Parser(new SpecLoader(specText), argv, { pathKind });
 * const result = parser.parse();
 * ```
 */
export class Parser {
  private readonly _specSource: CliSpec | SpecLoader;
  private readonly _argv: string[];
  private readonly _options: ParserOptions;
  private readonly _limits: Readonly<Limits>;

  /**
   * @param spec - A loaded spec, or a loader that will produce one.
   * @param argv - The full argv array, including argv[0] (program path).
   * @param options - Injected collaborators.
   */
  constructor(spec: CliSpec | SpecLoader, argv: string[], options: ParserOptions = {}) {
    this._specSource = spec;
    this._argv = argv;
    this._options = options;
    this._limits = resolveLimits(options.limits);
  }

  /**
   * Parse the argv and return a `ParserResult`.
   *
   * Returns:
   * - `ParseResult` if parsing succeeds normally
   * - `HelpResult` if --help or -h is encountered
   * - `VersionResult` if --version is encountered
   *
   * Throws:
   * - `SpecError` if the spec file is invalid
   * - `ParseErrors` if one or more parse errors occurred
   */
  parse(): ParserResult {
    const source = this._specSource;
    const spec = source instanceof SpecLoader ? source.load() : source;

    // §6.1 Preprocessing: strip the program invocation prefix from argv.
    //
    // The parser accepts argv in two typical formats:
    //
    // Format A — Direct / test invocation:
    //   ["programname", "arg1", "arg2", ...]
    //   argv[0] is (or ends with) the spec name → strip 1
    //
    // Format B — Node.js process.argv:
    //   ["/usr/bin/node", "/path/to/script.js", "arg1", ...]
    //   argv[0] does NOT match the spec name → strip 2
    //
    // We detect format A by checking if argv[0] ends with the spec name.
    const rawArgv = this._argv;
    let workingArgv: string[];

    if (rawArgv.length === 0) {
      workingArgv = [];
    } else {
      const first = rawArgv[0];
      const matchesSpecName =
        first === spec.name ||
        first.endsWith(`/${spec.name}`) ||
        first.endsWith(`\\${spec.name}`);

      if (matchesSpecName) {
        // Format A: strip 1 (argv[0] is the program name)
        workingArgv = rawArgv.slice(1);
      } else {
        // Format B: strip 2 (argv[0]=node, argv[1]=script)
        workingArgv = rawArgv.slice(2);
      }
    }

    const program = spec.name;
    checkArgvLimits(workingArgv, this._limits, program);

    // --- Phases 1 and 2: one pass over the arguments ---
    const {
      parsedFlags,
      positionalTokens,
      earlyReturn,
      explicitFlags,
      commandPath,
      commandNode,
    } = this._scan(spec, workingArgv);

    if (earlyReturn !== null) {
      return earlyReturn;
    }

    // Build full command path including program name
    const fullCommandPath = [program, ...commandPath];

    // Build the active flag set for the resolved scope
    const activeFlags = this._buildActiveFlagSet(spec, commandPath, commandNode);

    // --- Phase 3: Validation ---

    // 6.4.1: Positional argument resolution
    const argDefs = commandNode ? commandNode.arguments : spec.arguments;
    // One more than is reported, so that the list can be known to be cut.
    const resolver = new PositionalResolver(argDefs, {
      pathKind: this._options.pathKind,
      maxErrors: this._limits.maxDiagnostics + 1,
    });
    const { result: parsedArgs, errors: argErrors } = resolver.resolve(
      positionalTokens,
      Object.fromEntries(parsedFlags),
      fullCommandPath,
    );

    // 6.4.2: Flag constraint validation
    const exclusiveGroups = commandNode
      ? commandNode.mutuallyExclusiveGroups
      : spec.mutuallyExclusiveGroups;
    const validator = new FlagValidator(activeFlags, exclusiveGroups);
    // The other two classes take a plain object. Object.fromEntries defines
    // own properties, so even an id like "__proto__" is just a key.
    const flagErrors = validator.validate(Object.fromEntries(parsedFlags), fullCommandPath);
    // Joined with `concat`, not `errors.push(...list)`: a spread passes each
    // element as a function argument, and a caller who raised `maxArgs` can
    // have more bad values than the call stack holds.
    const errors: ParseError[] = argErrors.concat(flagErrors);

    if (errors.length > 0) {
      const max = this._limits.maxDiagnostics;
      throw new ParseErrors(errors.slice(0, max), errors.length > max);
    }

    // Fill in defaults for any flags not present in parsedFlags
    this._applyFlagDefaults(activeFlags, parsedFlags);

    const parseResult: ParseResult = {
      program,
      commandPath: fullCommandPath,
      flags: Object.fromEntries(parsedFlags),
      arguments: parsedArgs,
      explicitFlags,
    };

    return parseResult;
  }

  // ---------------------------------------------------------------------------
  // Phases 1 and 2: Scanning and routing
  // ---------------------------------------------------------------------------

  /**
   * Read argv once, routing to subcommands and collecting flags and
   * positional tokens.
   *
   * Returns the command reached, parsedFlags, positionalTokens, and an
   * earlyReturn if --help or --version was encountered.
   *
   * === The scope grows as we go ===
   *
   *     git  -C dir     remote        add         -f   origin
   *          global     command       command     add's flag
   *          scope:     + remote's    + add's
   *
   * A flag is looked up in the scope where it stands: the global flags plus
   * the flags of the commands already named. Root `flags` belong to the root
   * scope only.
   */
  private _scan(
    spec: CliSpec,
    argv: string[],
  ): {
    parsedFlags: Map<string, unknown>;
    positionalTokens: string[];
    earlyReturn: HelpResult | VersionResult | null;
    explicitFlags: string[];
    /** Canonical command names, without the program name. */
    commandPath: string[];
    /** The deepest command reached, or null at the root. */
    commandNode: CommandDef | null;
  } {
    const commandPath: string[] = [];
    let commandNode = null as CommandDef | null; // changed by `enter`
    let commands = spec.commands;
    let activeFlags = this._buildActiveFlagSet(spec, commandPath, commandNode);
    let classifier = new TokenClassifier(activeFlags);
    // A Map, not `{}`: flag ids are data from a spec (CWE-1321).
    const parsedFlags = new Map<string, unknown>();
    // The definitions of the flags supplied so far, to check, on entering a
    // command, that each of them still exists there.
    const supplied = new Set<FlagDef>();
    const positionalTokens: string[] = [];
    const errors = new Diagnostics(this._limits.maxDiagnostics);
    // Set by the first undeclared flag. What follows one may be its value
    // (`--pasword hunter2`), so it is not quoted back as an unknown command.
    let sawUnknownFlag = false;
    const unknownFlag = (token: string, index: number, suggestion?: string): void => {
      sawUnknownFlag = true;
      errors.push(this._unknownFlag(token, index, fullPath(), suggestion));
    };
    // v1.1: Track which flags were explicitly set by the user.
    // Every time a flag token is consumed, its ID is appended here.
    const explicitFlags: string[] = [];

    // Initialize the modal state machine for parse mode tracking
    const modeMachine = buildParseModeMachine();
    // The assertion stops TypeScript narrowing to "SCANNING": the closures
    // below change the mode, which its flow analysis does not follow.
    let parseMode = "SCANNING" as "SCANNING" | "FLAG_VALUE" | "END_OF_FLAGS";

    // Pending flag for FLAG_VALUE mode
    let pendingFlag = null as FlagDef | null;

    // For traditional mode: check if argv[0] should be treated as stacked flags
    let traditionalHandled = false;

    // Set by --help. The scan goes on, so that commands named later are still
    // found; the help text is made when the path is complete.
    let helpRequested = false;

    // A flag that takes a value is met. If it has a default_when_present, the
    // next token is its value only if it is one of the enum values; otherwise
    // the flag takes the default and the next token is read on its own.
    const takeValue = (flag: FlagDef, next: string | undefined): void => {
      supplied.add(flag);
      if (
        flag.defaultWhenPresent !== undefined &&
        (next === undefined || !flag.enumValues.includes(next))
      ) {
        this._assignFlagValue(flag, flag.defaultWhenPresent, parsedFlags, errors, fullPath());
      } else {
        pendingFlag = flag;
        modeMachine.switchMode("to_flag_value");
        parseMode = "FLAG_VALUE";
      }
    };

    // A flag that takes no value: set it, or count it.
    const setSwitch = (flag: FlagDef): void => {
      // Built-in help, however it was typed (-h, -vh, `tar xh`): remembered
      // and answered at the end. It is not a value in the result.
      if (flag === BUILTIN_HELP) {
        helpRequested = true;
        return;
      }
      supplied.add(flag);
      explicitFlags.push(flag.id);
      if (flag.type === "count") {
        // v1.1: Count flags increment by 1 on each occurrence.
        this._incrementCountFlag(flag, parsedFlags);
      } else {
        this._assignFlagValue(flag, true, parsedFlags, errors, fullPath());
      }
    };

    const rejectAttachedValue = (flag: FlagDef): void => {
      errors.push({
        errorType: "unexpected_value",
        message: `${this._flagDisplay(flag)} does not take a value`,
        context: fullPath(),
      });
    };

    // A flag with its value attached (`--name=value`, `-xVALUE`).
    const setAttached = (flag: FlagDef, raw: string): void => {
      supplied.add(flag);
      explicitFlags.push(flag.id);
      if (flag.type === "boolean" || flag.type === "count") {
        rejectAttachedValue(flag);
        return;
      }
      const coerced = coerceValue(
        raw,
        flag.type,
        flag.id,
        fullPath(),
        flag.enumValues,
        this._options.pathKind,
      );
      if ("error" in coerced) {
        errors.push(coerced.error);
      } else {
        this._assignFlagValue(flag, coerced.value, parsedFlags, errors, fullPath());
      }
    };

    // A stack such as "-vvm": set each flag in turn. Only the last can take a
    // value (the classifier ends the stack there): the text attached to it,
    // or else the next argument. An optional-value flag that is not last takes
    // its default, which is what `takeValue` does when offered no next token.
    const handleStack = (stack: StackedFlagsToken, next: string | undefined): void => {
      stack.chars.forEach((char, index) => {
        // STACKED_FLAGS holds declared short flags only.
        const flag = classifier.lookupByShort(char)!;
        const last = index === stack.chars.length - 1;
        if (flag.type === "boolean" || flag.type === "count") {
          setSwitch(flag);
        } else if (last && stack.value !== undefined) {
          setAttached(flag, stack.value);
        } else {
          explicitFlags.push(flag.id);
          takeValue(flag, last ? next : undefined);
        }
      });
    };

    // The command path as error messages show it, program name first.
    const fullPath = (): string[] => [spec.name, ...commandPath];

    // Enter a command: the scope changes, and with it the classifier. Root
    // flags, and global flags a command does not inherit, do not follow.
    const enter = (cmd: CommandDef): void => {
      commandPath.push(cmd.name); // always use canonical name
      commandNode = cmd;
      commands = cmd.commands;
      activeFlags = this._buildActiveFlagSet(spec, commandPath, commandNode);
      classifier = new TokenClassifier(activeFlags);
      for (const flag of supplied) {
        if (!activeFlags.includes(flag)) {
          errors.push({
            errorType: "unknown_flag",
            message: `Flag '${this._flagDisplay(flag)}' is not valid for command '${cmd.name}'`,
            context: fullPath(),
          });
          supplied.delete(flag);
          parsedFlags.delete(flag.id);
        }
      }
    };

    for (let i = 0; i < argv.length; i++) {
      const token = argv[i];

      // Handle traditional mode for first token
      if (
        spec.parsingMode === "traditional" &&
        !traditionalHandled &&
        parseMode === "SCANNING"
      ) {
        traditionalHandled = true;
        // If argv[0] doesn't start with "-" and isn't a known command name,
        // treat it as stacked flags without a leading dash.
        if (!token.startsWith("-")) {
          const isKnownCommand = spec.commands.some(
            (c) => c.name === token || c.aliases.includes(token),
          );
          if (!isKnownCommand) {
            // Try to classify as stacked flags
            const fakeToken = `-${token}`;
            const classified = classifier.classify(fakeToken);
            if (classified.type === "STACKED_FLAGS") {
              handleStack(classified, argv[i + 1]);
              continue;
            }
            // Fall through to positional handling
          }
        }
      }

      switch (parseMode) {
        case "FLAG_VALUE": {
          // The entire token is the value for pendingFlag
          if (pendingFlag !== null) {
            const coerced = coerceValue(
              token,
              pendingFlag.type,
              pendingFlag.id,
              fullPath(),
              pendingFlag.enumValues,
              this._options.pathKind,
            );
            if ("error" in coerced) {
              errors.push(coerced.error);
            } else {
              this._assignFlagValue(pendingFlag, coerced.value, parsedFlags, errors, fullPath());
            }
            pendingFlag = null;
          }
          // Switch back to SCANNING
          modeMachine.switchMode("to_scanning");
          parseMode = "SCANNING";
          break;
        }

        case "END_OF_FLAGS": {
          // All tokens after "--" are positional. In subcommand_first mode the
          // first non-flag argument is never a positional, so without a
          // command before it, it is an unknown one.
          if (
            spec.parsingMode === "subcommand_first" &&
            commandPath.length === 0 &&
            positionalTokens.length === 0
          ) {
            errors.push(
              sawUnknownFlag
                ? this._unnamedCommand(token, i, fullPath())
                : this._unknownCommand(token, commands, fullPath()),
            );
          }
          positionalTokens.push(token);
          break;
        }

        case "SCANNING": {
          const classified = classifier.classify(token);

          switch (classified.type) {
            case "END_OF_FLAGS": {
              modeMachine.switchMode("to_end_of_flags");
              parseMode = "END_OF_FLAGS";
              break;
            }

            case "LONG_FLAG": {
              // Check for --help and --version early
              if (classified.name === "help" && spec.builtinFlags.help) {
                helpRequested = true;
                break;
              }
              if (classified.name === "version" && spec.builtinFlags.version && spec.version) {
                if (helpRequested) break; // help was asked for first
                // A loaded spec's version is already safe; a hand-built one is escaped.
                const versionResult: VersionResult = {
                  version: escapeText(spec.version),
                };
                return {
                  parsedFlags,
                  positionalTokens,
                  earlyReturn: versionResult,
                  explicitFlags,
                  commandPath,
                  commandNode,
                };
              }

              const flag = classifier.lookupByLong(classified.name);
              if (!flag && errors.full) {
                sawUnknownFlag = true;
                errors.truncated = true; // no suggestion worth working out
              } else if (!flag) {
                const candidates = activeFlags
                  .flatMap((f) => [f.long, ...(f.longAliases ?? [])])
                  .filter((name) => name !== undefined)
                  .map((name) => `--${name}`);
                const suggestion = this._suggest(`--${classified.name}`, candidates);
                unknownFlag(token, i, suggestion);
              } else if (flag.type === "boolean" || flag.type === "count") {
                setSwitch(flag);
              } else {
                explicitFlags.push(flag.id);
                takeValue(flag, argv[i + 1]);
              }
              break;
            }

            case "LONG_FLAG_WITH_VALUE": {
              // The enabled built-in spelling takes precedence over the active
              // flag lookup, even for a CliSpec supplied directly by the caller.
              if (classified.name === "help" && spec.builtinFlags.help) {
                rejectAttachedValue(BUILTIN_HELP);
                break;
              }
              const flag = classifier.lookupByLong(classified.name);
              if (!flag) {
                unknownFlag(token, i);
              } else {
                setAttached(flag, classified.value);
              }
              break;
            }

            case "SINGLE_DASH_LONG": {
              const flag = classifier.lookupBySingleDashLong(classified.name);
              if (!flag) {
                unknownFlag(token, i);
              } else if (flag.type === "boolean" || flag.type === "count") {
                setSwitch(flag);
              } else {
                explicitFlags.push(flag.id);
                takeValue(flag, argv[i + 1]);
              }
              break;
            }

            case "SHORT_FLAG": {
              const flag = classifier.lookupByShort(classified.char);
              if (!flag) {
                unknownFlag(token, i);
              } else if (flag.type === "boolean" || flag.type === "count") {
                setSwitch(flag);
              } else {
                explicitFlags.push(flag.id);
                takeValue(flag, argv[i + 1]);
              }
              break;
            }

            case "SHORT_FLAG_WITH_VALUE": {
              const flag = classifier.lookupByShort(classified.char);
              if (!flag) {
                unknownFlag(token, i);
              } else {
                setAttached(flag, classified.value);
              }
              break;
            }

            case "STACKED_FLAGS": {
              handleStack(classified, argv[i + 1]);
              break;
            }

            case "POSITIONAL": {
              // Commands are recognised only before the first positional.
              if (positionalTokens.length === 0) {
                const found = commands.find(
                  (c) => c.name === token || c.aliases.includes(token),
                );
                if (found) {
                  enter(found);
                  break;
                }
              }
              // Only the first non-flag argument can be the unknown command.
              if (
                spec.parsingMode === "subcommand_first" &&
                commandPath.length === 0 &&
                positionalTokens.length === 0
              ) {
                errors.push(
              sawUnknownFlag
                ? this._unnamedCommand(token, i, fullPath())
                : this._unknownCommand(token, commands, fullPath()),
            );
              }
              if (spec.parsingMode === "posix") {
                // In POSIX mode, first positional ends flag scanning
                modeMachine.switchMode("to_end_of_flags");
                parseMode = "END_OF_FLAGS";
              }
              positionalTokens.push(classified.value);
              break;
            }

            case "UNKNOWN_FLAG": {
              if (errors.full) {
                sawUnknownFlag = true;
                errors.truncated = true;
                break;
              }
              const candidates = activeFlags.flatMap((f) => {
                const parts: string[] = [];
                if (f.short) parts.push(`-${f.short}`);
                if (f.long) parts.push(`--${f.long}`);
                if (f.singleDashLong) parts.push(`-${f.singleDashLong}`);
                return parts;
              });
              const suggestion = this._suggest(beforeEquals(classified.raw), candidates);
              unknownFlag(token, i, suggestion);
              break;
            }
          }
          break;
        }
      }
    }

    // Help wins over anything else that is wrong with the line.
    if (helpRequested) {
      const help: HelpResult = {
        text: new HelpGenerator(spec, commandPath).generate(),
        commandPath: fullPath(),
      };
      return {
        parsedFlags,
        positionalTokens,
        earlyReturn: help,
        explicitFlags,
        commandPath,
        commandNode,
      };
    }

    // If we ended in FLAG_VALUE mode, the value was never provided. (A flag
    // with a default_when_present never waits at the end of the line.)
    if (parseMode === "FLAG_VALUE" && pendingFlag !== null) {
      errors.push({
        errorType: "invalid_value",
        message: `Flag '${this._flagDisplay(pendingFlag)}' requires a value`,
        context: fullPath(),
      });
    }

    // If there are scan errors, throw them now
    if (errors.length > 0) {
      throw new ParseErrors(errors.list, errors.truncated);
    }

    return {
      parsedFlags,
      positionalTokens,
      earlyReturn: null,
      explicitFlags,
      commandPath,
      commandNode,
    };
  }

  // ---------------------------------------------------------------------------
  // Helpers
  // ---------------------------------------------------------------------------

  /**
   * The error for a flag the spec does not declare. `token` is the whole
   * argument, which goes in `value`; very little of it goes in the message,
   * because a mistyped flag often has a secret stuck to it:
   *
   * | typed                | message names                             |
   * |----------------------|-------------------------------------------|
   * | `-Phunter2`          | `-P`, one dash and one character          |
   * | `--pasword=hunter2`  | `--pasword`, up to the first `=`          |
   * | `--pasword`          | `--pasword`, since `--password` explains it |
   * | `--passwordhunter2`  | nothing: its position and length          |
   */
  private _unknownFlag(
    token: string,
    index: number,
    context: string[],
    suggestion?: string,
  ): ParseError {
    const head = beforeEquals(token);
    let shown: string;
    if (!token.startsWith("--")) {
      shown = this._quote(`-${String.fromCodePoint(token.codePointAt(1)!)}`);
    } else if (head.length < token.length || suggestion !== undefined) {
      shown = this._quote(head);
    } else {
      // Spread counts code points, not UTF-16 halves.
      shown = `at argument ${index + 1} (name not shown; ${[...token].length} characters)`;
    }
    return {
      errorType: "unknown_flag",
      message: `Unknown flag ${shown}${this._didYouMean(suggestion)}`,
      suggestion,
      value: token,
      context,
    };
  }

  /**
   * The unknown command that follows an unknown flag. It may be that flag's
   * value, so neither it nor a suggestion (which would hint at it) is shown.
   */
  private _unnamedCommand(token: string, index: number, context: string[]): ParseError {
    return {
      errorType: "unknown_command",
      message: `Unknown command at argument ${index + 1} (not shown: it follows an unknown flag)`,
      value: token,
      context,
    };
  }

  /** A typed name, safe to put in a message (see text-safety.ts). */
  private _quote(typed: string): string {
    return quoteTyped(typed, this._limits.maxSuggestionBytes);
  }

  /** The end of a message that has a suggestion, which comes from the spec. */
  private _didYouMean(suggestion: string | undefined): string {
    return suggestion ? `. Did you mean '${suggestion}'?` : "";
  }

  /** `bestMatch` under this parser's limits and meter. */
  private _suggest(target: string, candidates: string[]): string | undefined {
    return bestMatch(target, candidates, this._limits, this._options.onSuggestionWork);
  }

  /** The error for a subcommand_first line that names no known command. */
  private _unknownCommand(
    token: string,
    commands: CommandDef[],
    context: string[],
  ): ParseError {
    const name = beforeEquals(token);
    const suggestion = this._suggest(
      name,
      commands.flatMap((c) => [c.name, ...c.aliases]),
    );
    return {
      errorType: "unknown_command",
      message: `Unknown command ${this._quote(name)}${this._didYouMean(suggestion)}`,
      suggestion,
      value: token,
      context,
    };
  }

  /**
   * Increment a count flag by 1.
   *
   * v1.1: Count flags behave like boolean flags in that they consume no
   * value token. Each occurrence increments the counter. The default value
   * (when absent) is 0. In stacked short flags like `-vvv`, each character
   * calls this method once, producing a final count of 3.
   */
  private _incrementCountFlag(
    flag: FlagDef,
    parsedFlags: Map<string, unknown>,
  ): void {
    const current = parsedFlags.get(flag.id);
    parsedFlags.set(flag.id, typeof current === "number" ? current + 1 : 1);
  }

  /**
   * Assign a value to a flag in parsedFlags, handling repeatable flags.
   *
   * - Non-repeatable + already present → duplicate_flag error
   * - Repeatable → append to array
   * - First occurrence → set directly
   */
  private _assignFlagValue(
    flag: FlagDef,
    value: unknown,
    parsedFlags: Map<string, unknown>,
    errors: Diagnostics,
    context: string[],
  ): void {
    if (flag.repeatable) {
      const values = parsedFlags.get(flag.id);
      if (Array.isArray(values)) {
        values.push(value);
      } else {
        parsedFlags.set(flag.id, [value]);
      }
    } else {
      if (parsedFlags.has(flag.id)) {
        errors.push({
          errorType: "duplicate_flag",
          message: `${this._flagDisplay(flag)} specified more than once`,
          context,
        });
      }
      parsedFlags.set(flag.id, value);
    }
  }

  /**
   * Fill in default values for flags not set during scanning.
   *
   * After validation passes, every flag in scope should have a value.
   * Absent booleans get false; absent non-booleans get null (or their default).
   */
  private _applyFlagDefaults(
    activeFlags: FlagDef[],
    parsedFlags: Map<string, unknown>,
  ): void {
    for (const flag of activeFlags) {
      if (!parsedFlags.has(flag.id)) {
        if (flag.type === "count") {
          // v1.1: Count flags default to 0 when absent. A count is one number
          // even when the flag is marked repeatable.
          parsedFlags.set(flag.id, 0);
        } else if (flag.repeatable) {
          parsedFlags.set(flag.id, []);
        } else if (flag.type === "boolean") {
          parsedFlags.set(flag.id, false);
        } else {
          parsedFlags.set(flag.id, flag.default);
        }
      }
    }
  }

  /**
   * Build the active flag set for the resolved command scope.
   *
   * Per §6.3:
   *   active_flags = global_flags (if inherit_global_flags)
   *               + flags of every node in command_path
   *               + builtin flags (help, version)
   *
   * Note: `spec.flags` (root-level flags, §2.1) are only active when parsing
   * at root scope (commandPath is empty). Once inside a subcommand, only that
   * subcommand's own `flags` and `global_flags` apply.
   */
  private _buildActiveFlagSet(
    spec: CliSpec,
    commandPath: string[],
    commandNode: CommandDef | null,
  ): FlagDef[] {
    const flags: FlagDef[] = [];
    const seenIds = new Set<string>();

    const addFlags = (newFlags: FlagDef[]) => {
      for (const f of newFlags) {
        if (!seenIds.has(f.id)) {
          seenIds.add(f.id);
          flags.push(f);
        }
      }
    };

    // Global flags are valid at every level (unless overridden by inherit_global_flags)
    if (!commandNode || commandNode.inheritGlobalFlags) {
      addFlags(spec.globalFlags);
    }

    // Root-level flags: only active when at root scope (no subcommand routing)
    if (commandPath.length === 0) {
      addFlags(spec.flags);
    }

    // Flags from each command in the path
    if (commandPath.length > 0) {
      let commands = spec.commands;
      for (const segment of commandPath) {
        const cmd = commands.find(
          (c) => c.name === segment || c.aliases.includes(segment),
        );
        if (cmd) {
          addFlags(cmd.flags);
          commands = cmd.commands;
        }
      }
    }

    // Add builtin help flag
    if (spec.builtinFlags.help) {
      addFlags([BUILTIN_HELP]);
    }

    // Add builtin version flag if version is present in spec
    if (spec.builtinFlags.version && spec.version) {
      addFlags([BUILTIN_VERSION]);
    }

    return flags;
  }

  /** Format a flag for display in error messages. */
  private _flagDisplay(flag: FlagDef): string {
    const parts: string[] = [];
    if (flag.short) parts.push(`-${flag.short}`);
    if (flag.long) parts.push(`--${flag.long}`);
    if (flag.singleDashLong) parts.push(`-${flag.singleDashLong}`);
    return parts.join("/") || `--${flag.id}`;
  }
}
