/**
 * spec-loader.ts — Load, validate, and normalize a CLI spec JSON file.
 *
 * === What SpecLoader does ===
 *
 * The raw JSON spec is a flexible, human-friendly format with many optional
 * fields and defaults. SpecLoader performs four functions:
 *
 * 1. **Read** — Parse the spec TEXT as JSON. This module never opens a file;
 *    `api.host.ts` has a loader that reads one first.
 * 2. **Validate** — Check all required fields, cross-references, and structural
 *    invariants per §13 of the spec.
 * 3. **Normalize** — Fill in defaults, canonicalize camelCase names, convert
 *    arrays from undefined to [].
 * 4. **Build graphs** — Construct a DirectedGraph for the flag dependency (G_flag)
 *    of each scope and call `hasCycle()`. A cycle = spec error.
 *
 * The output of SpecLoader.load() is a `CliSpec` object — a well-typed,
 * ready-to-use internal representation with no optional arrays and no raw JSON.
 *
 * === Spec validation rules (§6.4.3) ===
 *
 * 1. `cli_builder_spec_version` must be "1.0".
 * 2. No duplicate flag `id`, command `id`, or argument `id` within any scope.
 * 3. Every flag has at least one of `short`, `long`, `single_dash_long`.
 * 4. All `conflicts_with` and `requires` IDs exist in the same scope or
 *    `global_flags`.
 * 5. All `mutually_exclusive_groups` reference valid flag IDs in the scope.
 * 6. `enum_values` is present and non-empty when `type` is "enum".
 * 7. At most one argument per scope has `variadic: true`.
 * 8. G_flag (requires edges) has no cycle in any scope, the root scope's
 *    global flags included, and no flag requires itself. The global flags are
 *    searched once, with the root's; each command then adds only its own.
 * 9. In each scope as the parser sees it, no two flags share an id or a
 *    spelling (short, long, long alias, single_dash_long), built-in --help
 *    and --version included.
 * 10. No id, long name or command name is `__proto__`, `prototype` or
 *    `constructor` (CWE-1321).
 *
 * Before any of these, the text's size and the whole spec's depth and string
 * lengths are checked (spec-guard.ts); while the rules run, every list and
 * the command tree are counted against limits.ts.
 *
 * @module spec-loader
 */

import { Graph } from "@coding-adventures/directed-graph";
import { SpecError, SpecLimitError } from "./errors.js";
import { resolveLimits, utf8Length } from "./limits.js";
import type { Limits } from "./limits.js";
import { checkSpecShape } from "./spec-guard.js";
import type {
  ArgDef,
  CliSpec,
  CommandDef,
  ExclusiveGroup,
  FlagDef,
  ParsingMode,
  ValueType,
} from "./types.js";

// ---------------------------------------------------------------------------
// Reserved names
// ---------------------------------------------------------------------------

/**
 * Names that mean something on every JavaScript object. A consumer reads
 * `result.flags[id]`; with one of these as the id, an absent entry would not be
 * `undefined` but a function or a prototype (CWE-1321). The parser also keeps
 * its own state in `Map`s, so this is the first of two defences, not the only
 * one. A `Set`, not an object, so that the check itself cannot be fooled.
 */
const RESERVED_NAMES: ReadonlySet<string> = new Set([
  "__proto__",
  "prototype",
  "constructor",
]);

/** Refuse a reserved id, long name or command name. */
function refuseReserved(name: string, what: string, path: string): void {
  if (RESERVED_NAMES.has(name)) {
    throw new SpecError(`${what} "${name}" at ${path} is a reserved name`);
  }
}

// ---------------------------------------------------------------------------
// SpecLoader class
// ---------------------------------------------------------------------------

/**
 * Loads, validates, and normalizes a CLI Builder JSON spec.
 *
 * Construct with the spec's text. Call `load()` to get the internal `CliSpec`
 * object. Throws `SpecError` on any validation failure.
 *
 * The loader caches the result after the first call — a spec is read once at
 * startup, not on every parse.
 *
 * @example
 * ```typescript
 * const loader = new SpecLoader('{"cli_builder_spec_version":"1.0", ...}');
 * const spec = loader.load(); // throws SpecError if invalid
 * ```
 */
export class SpecLoader {
  private readonly _specText: string;
  private _cached: CliSpec | null = null;
  protected readonly limits: Readonly<Limits>;
  /** Totals over the whole command tree, reset for each parse. */
  private _commandCount = 0;
  private _flagCount = 0;
  private readonly _onGraphEdges: ((edges: number) => void) | undefined;

  /**
   * @param options.onGraphEdges - Told the number of `requires` edges in each
   *   graph searched for a cycle. For measuring the loader's work.
   */
  constructor(
    specText: string,
    options: { limits?: Partial<Limits>; onGraphEdges?: (edges: number) => void } = {},
  ) {
    this._specText = specText;
    this.limits = resolveLimits(options.limits);
    this._onGraphEdges = options.onGraphEdges;
  }

  /**
   * Where the text comes from. A subclass that fetches the text from
   * somewhere else (see `api.host.ts`) overrides this and `describeSource`.
   */
  protected readSpecText(): string {
    return this._specText;
  }

  /** The source as error messages name it. */
  protected describeSource(): string {
    return "spec text";
  }

  /**
   * Load and validate the spec, returning the internal CliSpec.
   *
   * Results are cached after the first call. Subsequent calls return the
   * same object without reading the text again.
   *
   * @throws SpecError if the JSON is invalid or any validation check fails.
   */
  load(): CliSpec {
    if (this._cached !== null) {
      return this._cached;
    }

    // --- Step 1: Get the text and parse it ---
    const text = this.readSpecText();
    const maxBytes = this.limits.maxSpecBytes;
    if (utf8Length(text, maxBytes) > maxBytes) {
      throw new SpecLimitError(
        "SPEC_TOO_LARGE",
        "maxSpecBytes",
        `Failed to read ${this.describeSource()}: more than ${maxBytes} bytes`,
      );
    }
    let raw: Record<string, unknown>;
    try {
      raw = JSON.parse(text) as Record<string, unknown>;
    } catch {
      // The JSON parser's own message quotes the text, so it is not repeated.
      throw new SpecError(`Failed to read ${this.describeSource()}: not valid JSON`);
    }
    if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
      throw new SpecError(`Failed to read ${this.describeSource()}: not a JSON object`);
    }

    // --- Step 2: Validate and normalize ---
    this._cached = this._parseSpec(raw);
    return this._cached;
  }

  /**
   * Load a spec from an already-parsed object.
   *
   * Skips JSON parsing. Useful for embedding a spec directly in code.
   * Results are cached after the first call — subsequent calls return the same object.
   */
  loadFromObject(raw: Record<string, unknown>): CliSpec {
    if (this._cached !== null) {
      return this._cached;
    }
    this._cached = this._parseSpec(raw);
    return this._cached;
  }

  // ---------------------------------------------------------------------------
  // Private parsing helpers
  // ---------------------------------------------------------------------------

  /** Parse and validate the top-level spec object. */
  private _parseSpec(raw: Record<string, unknown>): CliSpec {
    checkSpecShape(raw, this.limits);
    this._commandCount = 0;
    this._flagCount = 0;

    // Rule 1: version check
    const specVersion = raw["cli_builder_spec_version"];
    if (specVersion !== "1.0") {
      throw new SpecError(
        `cli_builder_spec_version must be "1.0", got: ${JSON.stringify(specVersion)}`,
      );
    }

    // Required top-level fields
    const name = this._requireString(raw, "name");
    this._checkName(name, "spec");
    const description = this._requireString(raw, "description");

    // Optional fields with defaults
    const displayName =
      typeof raw["display_name"] === "string" ? raw["display_name"] : undefined;
    const version =
      typeof raw["version"] === "string" ? raw["version"] : undefined;

    const parsingMode = this._parseParsingMode(raw["parsing_mode"]);

    const builtinFlagsRaw = raw["builtin_flags"] as
      | Record<string, unknown>
      | undefined;
    const builtinFlags = {
      help: builtinFlagsRaw?.["help"] !== false,
      version: builtinFlagsRaw?.["version"] !== false,
    };

    // Parse global_flags first — they are available in every scope
    const globalFlags = this._parseFlagArray(
      raw["global_flags"],
      "global_flags",
      [],
    );

    // Parse root-level flags, arguments, commands, exclusive groups
    const flags = this._parseFlagArray(raw["flags"], "flags", globalFlags);
    const args = this._parseArgArray(raw["arguments"], "arguments");
    const commands = this._parseCommandArray(
      raw["commands"],
      "commands",
      globalFlags,
      1,
    );
    const mutuallyExclusiveGroups = this._parseExclusiveGroups(
      raw["mutually_exclusive_groups"],
      "mutually_exclusive_groups",
      flags,
    );

    // Rule 7: at most one variadic argument per scope
    this._checkVariadicCount(args, "root");

    // Rule 8: check G_flag for cycles in root scope. The global flags belong
    // to it, so a cycle among them is found even if no command inherits them.
    this._checkFlagGraphCycle([...globalFlags, ...flags], "root");

    const spec: CliSpec = {
      specVersion: "1.0",
      name,
      displayName,
      description,
      version,
      parsingMode,
      builtinFlags,
      globalFlags,
      flags,
      arguments: args,
      commands,
      mutuallyExclusiveGroups,
    };

    // Rule 9: needs the whole command tree, so it runs last.
    this._checkAllScopes(spec);

    return spec;
  }

  /**
   * Rule 9: walk every scope the parser can be in, and refuse two flags that
   * would answer to the same thing there. The second of them could never be
   * reached: lookups take the first.
   *
   * A scope is what the parser's active flag set holds:
   *
   *     root      global + root flags                      + built-ins
   *     command   global (if inherited) + flags of every
   *               command on the path                      + built-ins
   */
  private _checkAllScopes(spec: CliSpec): void {
    this._checkSpellings(spec, [...spec.globalFlags, ...spec.flags], "root");

    const visit = (commands: CommandDef[], inherited: FlagDef[], path: string) => {
      for (const cmd of commands) {
        const own = [...inherited, ...cmd.flags];
        const scope = cmd.inheritGlobalFlags ? [...spec.globalFlags, ...own] : own;
        const here = `${path} ${cmd.name}`;
        this._checkSpellings(spec, scope, here);
        visit(cmd.commands, own, here);
      }
    };
    visit(spec.commands, [], "root");
  }

  /**
   * Check one scope. There are two namespaces, told apart by how they are
   * typed: `--name` (long names and aliases) and `-name` (short and
   * single_dash_long, which the classifier tries on the same token).
   */
  private _checkSpellings(spec: CliSpec, scope: FlagDef[], scopeName: string): void {
    this._checkCount(scope.length, "maxFlagsPerScope", `flags in scope "${scopeName}"`);

    const ids = new Set<string>();
    const spellings = new Map<string, string>(); // spelling -> who claimed it

    // The built-ins claim their long names first. `-h` is not claimed: a spec
    // may take it over, and `--help` still works.
    if (spec.builtinFlags.help) spellings.set("--help", "the built-in help");
    if (spec.builtinFlags.version && spec.version) {
      spellings.set("--version", "the built-in version");
    }

    for (const flag of scope) {
      if (ids.has(flag.id)) {
        throw new SpecError(`Duplicate flag id "${flag.id}" in scope "${scopeName}"`);
      }
      ids.add(flag.id);

      // A flag may say "-x" twice (short and single_dash_long) without any
      // ambiguity, so the single-dash names are de-duplicated per flag. A long
      // alias repeating the flag's own long name is refused (spec §2.2).
      const singleDash = new Set(
        [flag.short, flag.singleDashLong].filter((n) => n !== undefined),
      );
      const typed = [
        ...[...singleDash].map((n) => `-${n}`),
        ...(flag.long === undefined ? [] : [`--${flag.long}`]),
        ...(flag.longAliases ?? []).map((n) => `--${n}`),
      ];
      for (const spelling of typed) {
        const other = spellings.get(spelling);
        if (other !== undefined) {
          throw new SpecError(
            `Flag "${flag.id}" is ambiguous with ${other}: both are "${spelling}" in scope "${scopeName}"`,
          );
        }
        spellings.set(spelling, `flag "${flag.id}"`);
      }
    }
  }

  /** Parse parsing_mode field, defaulting to "gnu". */
  private _parseParsingMode(raw: unknown): ParsingMode {
    const valid: ParsingMode[] = ["gnu", "posix", "subcommand_first", "traditional"];
    if (raw === undefined || raw === null) return "gnu";
    if (typeof raw !== "string" || !valid.includes(raw as ParsingMode)) {
      throw new SpecError(
        `parsing_mode must be one of ${valid.join(", ")}, got: ${JSON.stringify(raw)}`,
      );
    }
    return raw as ParsingMode;
  }

  /** Parse an array of flag definitions from raw JSON. */
  private _parseFlagArray(
    raw: unknown,
    fieldPath: string,
    globalFlags: FlagDef[],
  ): FlagDef[] {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) {
      throw new SpecError(`${fieldPath} must be an array`);
    }
    this._checkCount(raw.length, "maxFlagsPerScope", `entries in ${fieldPath}`);
    this._flagCount += raw.length;
    this._checkCount(this._flagCount, "maxFlags", "flags in the spec");

    const flags: FlagDef[] = [];
    const seenIds = new Set<string>();

    for (let i = 0; i < raw.length; i++) {
      const item = raw[i] as Record<string, unknown>;
      const flag = this._parseFlagDef(item, `${fieldPath}[${i}]`);

      // Rule 2: no duplicate IDs
      if (seenIds.has(flag.id)) {
        throw new SpecError(`Duplicate flag id "${flag.id}" in ${fieldPath}`);
      }
      seenIds.add(flag.id);
      flags.push(flag);
    }

    // Rule 4: validate conflicts_with and requires references
    const allFlagIds = new Set([
      ...globalFlags.map((f) => f.id),
      ...flags.map((f) => f.id),
    ]);
    for (const flag of flags) {
      for (const ref of flag.conflictsWith) {
        if (!allFlagIds.has(ref)) {
          throw new SpecError(
            `Flag "${flag.id}" conflicts_with unknown flag id "${ref}" in ${fieldPath}`,
          );
        }
      }
      for (const ref of flag.requires) {
        if (!allFlagIds.has(ref)) {
          throw new SpecError(
            `Flag "${flag.id}" requires unknown flag id "${ref}" in ${fieldPath}`,
          );
        }
      }
      for (const ref of flag.requiredUnless) {
        if (!allFlagIds.has(ref)) {
          throw new SpecError(
            `Flag "${flag.id}" required_unless unknown flag id "${ref}" in ${fieldPath}`,
          );
        }
      }
    }

    return flags;
  }

  /** Parse a single flag definition object. */
  private _parseFlagDef(
    raw: Record<string, unknown>,
    path: string,
  ): FlagDef {
    const id = this._requireString(raw, "id", path);
    const description = this._requireString(raw, "description", path);
    const type = this._parseValueType(raw["type"], path);

    // Rule 3: at least one of short, long, single_dash_long
    const short =
      typeof raw["short"] === "string" ? raw["short"] : undefined;
    const long =
      typeof raw["long"] === "string" ? raw["long"] : undefined;
    const singleDashLong =
      typeof raw["single_dash_long"] === "string"
        ? raw["single_dash_long"]
        : undefined;

    for (const n of [id, short, long, singleDashLong, raw["value_name"]]) {
      this._checkName(n, path);
    }
    for (const field of ["enum_values"]) this._checkList(raw, field, "maxEnumValues", path);
    for (const field of ["conflicts_with", "requires", "required_unless"]) {
      this._checkList(raw, field, "maxIdReferences", path);
    }
    this._checkList(raw, "long_aliases", "maxAliases", path);
    refuseReserved(id, "flag id", path);
    if (long !== undefined) refuseReserved(long, "long name", path);
    const longAliases = this._parseLongAliases(raw["long_aliases"], long, path);

    if (!short && !long && !singleDashLong) {
      throw new SpecError(
        `Flag "${id}" at ${path} must have at least one of: short, long, single_dash_long`,
      );
    }

    // Rule 6: enum_values required when type is "enum"
    const enumValues = Array.isArray(raw["enum_values"])
      ? (raw["enum_values"] as string[])
      : [];
    if (type === "enum" && enumValues.length === 0) {
      throw new SpecError(
        `Flag "${id}" at ${path} has type "enum" but enum_values is absent or empty`,
      );
    }

    // v1.1: default_when_present — only valid for enum flags.
    // When present, the value must be a member of enum_values.
    const defaultWhenPresent =
      typeof raw["default_when_present"] === "string"
        ? raw["default_when_present"]
        : undefined;

    if (defaultWhenPresent !== undefined) {
      if (type !== "enum") {
        throw new SpecError(
          `Flag "${id}" at ${path} has default_when_present but type is "${type}" (must be "enum")`,
        );
      }
      if (!enumValues.includes(defaultWhenPresent)) {
        throw new SpecError(
          `Flag "${id}" at ${path} has default_when_present "${defaultWhenPresent}" which is not in enum_values: ${enumValues.join(", ")}`,
        );
      }
    }

    const repeatable = raw["repeatable"] === true;
    return {
      id,
      short,
      long,
      longAliases,
      singleDashLong,
      description,
      type,
      required: raw["required"] === true,
      default: this._parseDefault(
        raw["default"], path, repeatable && type !== "count" ? type : undefined, enumValues,
      ),
      valueName:
        typeof raw["value_name"] === "string" ? raw["value_name"] : undefined,
      enumValues,
      defaultWhenPresent,
      conflictsWith: Array.isArray(raw["conflicts_with"])
        ? (raw["conflicts_with"] as string[])
        : [],
      requires: Array.isArray(raw["requires"])
        ? (raw["requires"] as string[])
        : [],
      requiredUnless: Array.isArray(raw["required_unless"])
        ? (raw["required_unless"] as string[])
        : [],
      repeatable,
    };
  }

  /**
   * Parse `long_aliases` (spec §2.2): other `--` spellings of one flag. They
   * need a canonical `long` name, and are written without the dashes. An `=`
   * could never be typed, because it separates a long flag from its value.
   */
  private _parseLongAliases(
    raw: unknown,
    long: string | undefined,
    path: string,
  ): string[] {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) {
      throw new SpecError(`${path}.long_aliases must be an array`);
    }
    if (raw.length > 0 && !long) {
      throw new SpecError(`${path}.long_aliases needs a "long" name to be an alias of`);
    }
    for (const alias of raw) {
      if (
        typeof alias !== "string" ||
        alias.length === 0 ||
        alias.startsWith("-") ||
        alias.includes("=")
      ) {
        throw new SpecError(
          `${path}.long_aliases entries must be non-empty names without a leading "-" or any "="`,
        );
      }
      this._checkName(alias, path);
      refuseReserved(alias, "long alias", path);
    }
    return [...(raw as string[])];
  }

  /** Parse an array of argument definitions. */
  private _parseArgArray(raw: unknown, fieldPath: string): ArgDef[] {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) {
      throw new SpecError(`${fieldPath} must be an array`);
    }
    this._checkCount(raw.length, "maxArgumentsPerScope", `entries in ${fieldPath}`);

    const args: ArgDef[] = [];
    const seenIds = new Set<string>();

    for (let i = 0; i < raw.length; i++) {
      const item = raw[i] as Record<string, unknown>;
      const arg = this._parseArgDef(item, `${fieldPath}[${i}]`);

      // Rule 2: no duplicate IDs
      if (seenIds.has(arg.id)) {
        throw new SpecError(`Duplicate argument id "${arg.id}" in ${fieldPath}`);
      }
      seenIds.add(arg.id);
      args.push(arg);
    }

    return args;
  }

  /** Parse a single argument definition. */
  private _parseArgDef(
    raw: Record<string, unknown>,
    path: string,
  ): ArgDef {
    const id = this._requireString(raw, "id", path);
    // Accept display_name (preferred) or name (backward compatibility).
    const display_name =
      typeof raw["display_name"] === "string"
        ? raw["display_name"]
        : this._requireString(raw, "name", path);
    const description = this._requireString(raw, "description", path);
    const type = this._parseValueType(raw["type"], path);
    for (const n of [id, display_name]) this._checkName(n, path);
    this._checkList(raw, "enum_values", "maxEnumValues", path);
    this._checkList(raw, "required_unless_flag", "maxIdReferences", path);
    refuseReserved(id, "argument id", path);
    const required = raw["required"] !== false; // defaults to true
    const variadic = raw["variadic"] === true;

    const defaultVariadicMin = required ? 1 : 0;
    const variadicMin =
      typeof raw["variadic_min"] === "number"
        ? raw["variadic_min"]
        : defaultVariadicMin;
    const variadicMax =
      typeof raw["variadic_max"] === "number" ? raw["variadic_max"] : null;

    // Rule 6: enum_values required when type is "enum"
    const enumValues = Array.isArray(raw["enum_values"])
      ? (raw["enum_values"] as string[])
      : [];
    if (type === "enum" && enumValues.length === 0) {
      throw new SpecError(
        `Argument "${id}" at ${path} has type "enum" but enum_values is absent or empty`,
      );
    }

    return {
      id,
      display_name,
      description,
      type,
      required,
      variadic,
      variadicMin,
      variadicMax,
      default: this._parseDefault(raw["default"], path, variadic ? type : undefined, enumValues),
      enumValues,
      requiredUnlessFlag: Array.isArray(raw["required_unless_flag"])
        ? (raw["required_unless_flag"] as string[])
        : [],
    };
  }

  /** Parse an array of command definitions (recursive). */
  private _parseCommandArray(
    raw: unknown,
    fieldPath: string,
    globalFlags: FlagDef[],
    depth: number,
  ): CommandDef[] {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) {
      throw new SpecError(`${fieldPath} must be an array`);
    }
    if (raw.length > 0 && depth > this.limits.maxCommandDepth) {
      throw new SpecLimitError(
        "SPEC_TOO_DEEP",
        "maxCommandDepth",
        `Commands are nested more than ${this.limits.maxCommandDepth} deep`,
      );
    }
    this._commandCount += raw.length;
    this._checkCount(this._commandCount, "maxCommands", "commands in the spec");

    const commands: CommandDef[] = [];
    const seenIds = new Set<string>();
    const seenNames = new Set<string>();

    for (let i = 0; i < raw.length; i++) {
      const item = raw[i] as Record<string, unknown>;
      const cmd = this._parseCommandDef(item, `${fieldPath}[${i}]`, globalFlags, depth);

      // Rule 2: no duplicate command IDs or names among siblings
      if (seenIds.has(cmd.id)) {
        throw new SpecError(`Duplicate command id "${cmd.id}" in ${fieldPath}`);
      }
      seenIds.add(cmd.id);

      const allNames = [cmd.name, ...cmd.aliases];
      for (const n of allNames) {
        if (seenNames.has(n)) {
          throw new SpecError(
            `Duplicate command name/alias "${n}" in ${fieldPath}`,
          );
        }
        seenNames.add(n);
      }

      commands.push(cmd);
    }

    return commands;
  }

  /** Parse a single command definition (recursively). */
  private _parseCommandDef(
    raw: Record<string, unknown>,
    path: string,
    globalFlags: FlagDef[],
    depth: number,
  ): CommandDef {
    const id = this._requireString(raw, "id", path);
    const name = this._requireString(raw, "name", path);
    const description = this._requireString(raw, "description", path);
    const aliases = Array.isArray(raw["aliases"])
      ? (raw["aliases"] as string[])
      : [];
    const inheritGlobalFlags = raw["inherit_global_flags"] !== false;

    this._checkList(raw, "aliases", "maxAliases", path);
    for (const n of [id, name, ...aliases]) this._checkName(n, path);
    refuseReserved(id, "command id", path);
    for (const n of [name, ...aliases]) refuseReserved(n, "command name", path);

    const effectiveGlobal = inheritGlobalFlags ? globalFlags : [];

    const flags = this._parseFlagArray(raw["flags"], `${path}.flags`, effectiveGlobal);
    const args = this._parseArgArray(raw["arguments"], `${path}.arguments`);
    const nestedCommands = this._parseCommandArray(
      raw["commands"],
      `${path}.commands`,
      globalFlags,
      depth + 1,
    );
    const mutuallyExclusiveGroups = this._parseExclusiveGroups(
      raw["mutually_exclusive_groups"],
      `${path}.mutually_exclusive_groups`,
      [...effectiveGlobal, ...flags],
    );

    // Rule 7: at most one variadic per scope
    this._checkVariadicCount(args, path);

    // Rule 8: check this command's own flags for a cycle. A global flag may
    // only require global flags, so no path leaves the global flags and comes
    // back: a cycle lies wholly among them (the root check finds it) or wholly
    // among the command's own. Adding the globals here again would repeat
    // their search for every command (CWE-407).
    this._checkFlagGraphCycle(flags, path);

    return {
      id,
      name,
      aliases,
      description,
      inheritGlobalFlags,
      flags,
      arguments: args,
      commands: nestedCommands,
      mutuallyExclusiveGroups,
    };
  }

  /** Parse mutually_exclusive_groups and validate flag references. */
  private _parseExclusiveGroups(
    raw: unknown,
    fieldPath: string,
    scopeFlags: FlagDef[],
  ): ExclusiveGroup[] {
    if (raw === undefined || raw === null) return [];
    if (!Array.isArray(raw)) {
      throw new SpecError(`${fieldPath} must be an array`);
    }
    this._checkCount(raw.length, "maxExclusiveGroups", `entries in ${fieldPath}`);

    const groups: ExclusiveGroup[] = [];
    const validIds = new Set(scopeFlags.map((f) => f.id));

    for (let i = 0; i < raw.length; i++) {
      const item = raw[i] as Record<string, unknown>;
      const id = this._requireString(item, "id", `${fieldPath}[${i}]`);

      if (!Array.isArray(item["flag_ids"])) {
        throw new SpecError(
          `${fieldPath}[${i}] missing required field "flag_ids"`,
        );
      }
      this._checkList(item, "flag_ids", "maxIdReferences", `${fieldPath}[${i}]`);
      const flagIds = item["flag_ids"] as string[];

      // Rule 5: all flag_ids must reference valid flags in scope
      for (const fid of flagIds) {
        if (!validIds.has(fid)) {
          throw new SpecError(
            `mutually_exclusive_group "${id}" references unknown flag id "${fid}" in ${fieldPath}`,
          );
        }
      }

      groups.push({
        id,
        flagIds,
        required: item["required"] === true,
      });
    }

    return groups;
  }

  /**
   * Build the flag dependency graph for a scope and check for cycles.
   *
   * G_flag has one node per flag ID. A directed edge A → B means
   * "flag A requires flag B" (from flag A's `requires` array).
   *
   * A cycle like A requires B and B requires A makes the spec logically
   * impossible — there is no valid invocation that satisfies it.
   */
  private _checkFlagGraphCycle(flags: FlagDef[], scopeName: string): void {
    // The graph library refuses a self-loop with a plain Error, so the
    // shortest cycle is reported here, as the SpecError it is.
    for (const flag of flags) {
      if (flag.requires.includes(flag.id)) {
        throw new SpecError(
          `Circular requires dependency detected in scope "${scopeName}": ` +
            `flag "${flag.id}" requires itself.`,
        );
      }
    }

    const graph = new Graph();

    for (const flag of flags) {
      graph.addNode(flag.id);
    }

    let edges = 0;
    for (const flag of flags) {
      for (const reqId of flag.requires) {
        // Only add edges between nodes that exist in this scope
        if (graph.hasNode(reqId)) {
          graph.addEdge(flag.id, reqId);
          edges += 1;
        }
      }
    }
    this._onGraphEdges?.(edges);

    if (graph.hasCycle()) {
      throw new SpecError(
        `Circular requires dependency detected in scope "${scopeName}". ` +
          `Check the "requires" fields of your flags.`,
      );
    }
  }

  /** Check that at most one argument in a scope is variadic. */
  private _checkVariadicCount(args: ArgDef[], scopeName: string): void {
    const variadicCount = args.filter((a) => a.variadic).length;
    if (variadicCount > 1) {
      throw new SpecError(
        `Scope "${scopeName}" has ${variadicCount} variadic arguments. At most one is allowed.`,
      );
    }
  }

  // ---------------------------------------------------------------------------
  // Low-level helpers
  // ---------------------------------------------------------------------------

  /** Refuse `count` above the named limit. `what` names the things counted. */
  private _checkCount(count: number, limit: keyof Limits, what: string): void {
    if (count > this.limits[limit]) {
      throw new SpecLimitError(
        "SPEC_LIMIT_EXCEEDED",
        limit,
        `Too many ${what}: more than ${this.limits[limit]}`,
      );
    }
  }

  /**
   * `_checkCount` for a list of strings: every list the format has is one.
   * Entries are put in messages and compared as names, so anything else is
   * refused here. A field that is not a list at all is left to its reader.
   */
  private _checkList(
    raw: Record<string, unknown>,
    field: string,
    limit: keyof Limits,
    path: string,
  ): void {
    const value = raw[field];
    if (Array.isArray(value)) {
      this._checkCount(value.length, limit, `entries in ${path}.${field}`);
      if (value.some((entry) => typeof entry !== "string")) {
        throw new SpecError(`${path}.${field} entries must be strings`);
      }
    }
  }

  /**
   * A `default` is a string, a number, a boolean, or a list of those for a
   * flag or argument that takes several. An object is a value of no type.
   */
  private _parseDefault(
    raw: unknown, path: string, listType: ValueType | undefined, enumValues: readonly string[],
  ): unknown {
    if (raw === undefined || raw === null) return null;
    if (!Array.isArray(raw) || listType === undefined) {
      const entries: unknown[] = Array.isArray(raw) ? raw : [raw];
      if (entries.some((entry) => entry !== null && typeof entry === "object")) {
        throw new SpecError(
          `${path}.default must be a string, number, boolean, or a list of those`,
        );
      }
      return raw;
    }

    // The shape walk visits populated entries. Bound the declared length
    // before visiting empty slots in a hand-built object.
    const length = raw.length;
    if (length > this.limits.maxSpecBytes) {
      throw new SpecLimitError("SPEC_TOO_LARGE", "maxSpecBytes", `${path}.default exceeds the spec value budget`);
    }
    const values: unknown[] = [];
    for (let index = 0; index < length; index++) {
      if (!Object.hasOwn(raw, index)) {
        throw new SpecError(`${path}.default must not contain empty slots`);
      }
      values.push(raw[index]);
    }
    let valid: boolean;
    switch (listType) {
      case "boolean":
        valid = values.every((value) => typeof value === "boolean");
        break;
      case "integer":
      case "count":
        valid = values.every(Number.isSafeInteger);
        break;
      case "float":
        valid = values.every(Number.isFinite);
        break;
      case "enum": {
        const choices = new Set(enumValues);
        valid = values.every((value) => typeof value === "string" && choices.has(value));
        break;
      }
      default:
        valid = values.every((value) => typeof value === "string" && value.length > 0);
    }
    if (!valid) {
      throw new SpecError(`${path}.default entries must match type "${listType}"`);
    }
    return values;
  }

  /** Refuse a name longer than `maxNameBytes`. Absent names are not judged. */
  private _checkName(name: unknown, path: string): void {
    const max = this.limits.maxNameBytes;
    if (typeof name === "string" && utf8Length(name, max) > max) {
      throw new SpecLimitError(
        "SPEC_LIMIT_EXCEEDED",
        "maxNameBytes",
        `A name at ${path} is longer than ${max} bytes`,
      );
    }
  }

  /** Require a string field on a raw object. Throws SpecError if missing. */
  private _requireString(
    raw: Record<string, unknown>,
    field: string,
    path = "spec",
  ): string {
    const val = raw[field];
    if (typeof val !== "string" || val.length === 0) {
      throw new SpecError(
        `${path} is missing required string field "${field}"`,
      );
    }
    return val;
  }

  /** Parse and validate a ValueType string. */
  private _parseValueType(raw: unknown, path: string): ValueType {
    const valid: ValueType[] = [
      "boolean",
      "count",
      "string",
      "integer",
      "float",
      "path",
      "file",
      "directory",
      "enum",
    ];
    if (typeof raw !== "string" || !valid.includes(raw as ValueType)) {
      throw new SpecError(
        // Only a string is quoted: `{"toString": 1}` cannot even be turned
        // into text, and would throw a TypeError here.
        `${path} has invalid type ${typeof raw === "string" ? `"${raw}"` : "(not a string)"}. ` +
          `Must be one of: ${valid.join(", ")}`,
      );
    }
    return raw as ValueType;
  }
}
