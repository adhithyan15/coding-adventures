/**
 * hardening.test.ts — the "resources and leaks" half of issue #22609.
 *
 * Each block names the weakness class it guards against. The resource tests
 * count work and check typed refusals; none of them measures time, which
 * would pass or fail with the speed of the machine.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { fileURLToPath } from "node:url";
import {
  Parser,
  PositionalResolver,
  SpecLoader,
  validateSpec,
} from "@coding-adventures/cli-builder/src/api.host.js";
import {
  kindOfStat,
  nodePathKind,
} from "@coding-adventures/cli-builder/src/node.host.js";
import { Parser as CoreParser } from "@coding-adventures/cli-builder/src/parser.js";
import { PositionalResolver as CoreResolver } from "@coding-adventures/cli-builder/src/positional-resolver.js";
import { SpecLoader as CoreSpecLoader } from "@coding-adventures/cli-builder/src/spec-loader.js";
import { validateSpecText } from "@coding-adventures/cli-builder/src/validate.js";
import { SpecError, ParseErrors } from "@coding-adventures/cli-builder/src/errors.js";
import { SpecLimitError, CliBuilderError } from "@coding-adventures/cli-builder/src/errors.js";
import {
  DEFAULT_LIMITS,
  resolveLimits,
  utf8Length,
} from "@coding-adventures/cli-builder/src/limits.js";
import type { Limits } from "@coding-adventures/cli-builder/src/limits.js";
import { validateSpecObject } from "@coding-adventures/cli-builder/src/validate.js";
import { readSpecFile } from "@coding-adventures/cli-builder/src/node.host.js";
import {
  escapeText,
  findUnsafe,
  quoteTyped,
} from "@coding-adventures/cli-builder/src/text-safety.js";
import { SpecUnsafeTextError } from "@coding-adventures/cli-builder/src/errors.js";
import { HelpGenerator } from "@coding-adventures/cli-builder/src/help-generator.js";
import type { PathKind } from "@coding-adventures/cli-builder/src/types.js";
import {
  BUILTIN_HELP,
  BUILTIN_VERSION,
} from "@coding-adventures/cli-builder/src/help-generator.js";

describe("the built-in flag definitions are frozen", () => {
  for (const [name, flag] of [
    ["--help", BUILTIN_HELP],
    ["--version", BUILTIN_VERSION],
  ] as const) {
    it(`${name} and its lists cannot be changed`, () => {
      expect(Object.isFrozen(flag)).toBe(true);
      for (const list of [
        flag.enumValues,
        flag.conflictsWith,
        flag.requires,
        flag.requiredUnless,
      ]) {
        expect(Object.isFrozen(list)).toBe(true);
        expect(() => list.push("x")).toThrow(TypeError);
      }
      expect(() => {
        (flag as { long: string }).long = "changed";
      }).toThrow(TypeError);
    });
  }
});

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/** The text of a minimal valid spec, plus whatever the test adds. */
function specText(extra: Record<string, unknown> = {}): string {
  return JSON.stringify({
    cli_builder_spec_version: "1.0",
    name: "t",
    description: "d",
    ...extra,
  });
}

/** Run `action` and return the parse errors it must throw. */
function parseErrors(action: () => unknown): ParseErrors {
  try {
    action();
  } catch (e) {
    if (e instanceof ParseErrors) return e;
    throw e;
  }
  throw new Error("expected ParseErrors, but nothing was thrown");
}

/** Run `action` and return the message of the SpecError it must throw. */
function specMessage(action: () => unknown): string {
  try {
    action();
  } catch (e) {
    if (e instanceof SpecError) return e.message;
    throw e;
  }
  throw new Error("expected SpecError, but nothing was thrown");
}

// ---------------------------------------------------------------------------
// P28: the core takes text and asks an injected pathKind
// ---------------------------------------------------------------------------

const FILE_ARGUMENT = specText({
  arguments: [{ id: "in", name: "IN", description: "d", type: "file" }],
});

/** A file system that is a table, with a record of what was asked. */
function fakeFiles(table: Record<string, PathKind>) {
  const asked: string[] = [];
  const pathKind = (path: string): PathKind => {
    asked.push(path);
    return table[path] ?? "missing";
  };
  return { pathKind, asked };
}

describe("the core judges paths only through the injected pathKind (P28)", () => {
  const parse = (args: string[], pathKind?: (path: string) => PathKind) =>
    new CoreParser(new CoreSpecLoader(FILE_ARGUMENT), ["t", ...args], {
      pathKind,
    }).parse();

  it("asks once per value, with the value unchanged", () => {
    const { pathKind, asked } = fakeFiles({ "virtual://a": "file" });
    const result = parse(["virtual://a"], pathKind);
    expect((result as { arguments: unknown }).arguments).toEqual({ in: "virtual://a" });
    expect(asked).toEqual(["virtual://a"]);
  });

  for (const [kind, words] of [
    ["directory", "is not a file"],
    ["other", "is not a file"],
    ["missing", "not found"],
  ] as const) {
    it(`refuses a value the function calls ${kind}`, () => {
      const error = parseErrors(() => parse(["x"], () => kind));
      expect(error.errors[0].message).toContain(words);
    });
  }

  it("treats a throwing function as missing and drops its text", () => {
    const error = parseErrors(() =>
      parse(["x"], () => {
        throw new Error("secret host detail");
      }),
    );
    expect(error.message).toContain("not found");
    expect(error.message.includes("secret")).toBe(false);
  });

  it("refuses a path value when no function was injected", () => {
    const error = parseErrors(() => parse(["package.json"]));
    expect(error.errors[0].errorType).toBe("path_check_unavailable");
  });

  it("does not ask about the empty string", () => {
    const { pathKind, asked } = fakeFiles({});
    parseErrors(() => parse([""], pathKind));
    expect(asked).toEqual([]);
  });

  it("checks directory values the same way, without a host", () => {
    const resolver = new CoreResolver(
      [
        {
          id: "d",
          display_name: "D",
          description: "d",
          type: "directory",
          required: true,
          variadic: false,
          variadicMin: 1,
          variadicMax: null,
          default: null,
          enumValues: [],
          requiredUnlessFlag: [],
        },
      ],
      { pathKind: () => "file" },
    );
    expect(resolver.resolve(["x"], {}, ["t"]).errors[0].message).toContain(
      "is not a directory",
    );
  });
});

describe("the Node adapters (node.host.ts)", () => {
  const here = fileURLToPath(import.meta.url);

  it("names files, directories and missing paths", () => {
    expect(nodePathKind(here)).toBe("file");
    expect(nodePathKind(fileURLToPath(new URL(".", import.meta.url)))).toBe("directory");
    expect(nodePathKind(`${here}.does-not-exist`)).toBe("missing");
  });

  it("calls anything else other", () => {
    expect(kindOfStat({ isFile: () => false, isDirectory: () => false })).toBe("other");
  });

  it("is what the path-taking Parser and PositionalResolver use by default", () => {
    const argument = new SpecLoader(
      fileURLToPath(new URL("./fixtures/valid-spec.json", import.meta.url)),
    ).load();
    expect(argument.name.length > 0).toBe(true);
    const result = new Parser(
      new CoreSpecLoader(FILE_ARGUMENT),
      ["t", here],
    ).parse();
    expect((result as { arguments: unknown }).arguments).toEqual({ in: here });
    expect(new PositionalResolver([]).resolve([], {}, ["t"]).errors).toEqual([]);
  });

  it("lets the path-taking Parser be given a spec file path, as before", () => {
    const path = fileURLToPath(new URL("./fixtures/valid-spec.json", import.meta.url));
    const help = new Parser(path, [new SpecLoader(path).load().name, "--help"]).parse();
    expect("text" in help).toBe(true);
  });

  it("lets a caller replace the adapter on the path-taking Parser", () => {
    const error = parseErrors(() =>
      new Parser(new CoreSpecLoader(FILE_ARGUMENT), ["t", here], {
        pathKind: () => "missing",
      }).parse(),
    );
    expect(error.message).toContain("not found");
  });

  it("lets a caller replace the adapter on the host PositionalResolver", () => {
    const argDefs = new CoreSpecLoader(FILE_ARGUMENT).load().arguments;
    const resolver = new PositionalResolver(argDefs, { pathKind: () => "missing" });
    expect(resolver.resolve([here], {}, ["t"]).errors.length).toBe(1);
  });
});

describe("loading from a file or from text", () => {
  it("reports an unreadable spec file without repeating Node's message", () => {
    const message = specMessage(() => new SpecLoader("/no/such/spec.json").load());
    expect(message).toBe("Failed to read spec file '/no/such/spec.json': ENOENT");
    expect(validateSpec("/no/such/spec.json").valid).toBe(false);
  });

  it("does not quote the content of a file that is not JSON (contract S6)", () => {
    const path = fileURLToPath(new URL("./fixtures/invalid-json.txt", import.meta.url));
    const result = validateSpec(path);
    expect(result.errors).toEqual([`Failed to read spec file '${path}': not valid JSON`]);
  });

  it("refuses text that is not a JSON object", () => {
    for (const text of ["null", "[]", "3", '"x"']) {
      expect(validateSpecText(text).errors).toEqual([
        "Failed to read spec text: not a JSON object",
      ]);
    }
    expect(validateSpecText(specText()).valid).toBe(true);
  });
});

// ---------------------------------------------------------------------------
// CWE-400 and CWE-674: limits
// ---------------------------------------------------------------------------

/** The SpecLimitError that loading `spec` must throw. */
function limitError(spec: unknown, limits?: Partial<Limits>): SpecLimitError {
  try {
    if (typeof spec === "string") new CoreSpecLoader(spec, { limits }).load();
    else new CoreSpecLoader("", { limits }).loadFromObject(spec as Record<string, unknown>);
  } catch (e) {
    if (e instanceof SpecLimitError) return e;
    throw e;
  }
  throw new Error("expected SpecLimitError, but the spec loaded");
}

/** A minimal spec object with the given additions. */
const specObject = (extra: Record<string, unknown>): Record<string, unknown> =>
  JSON.parse(specText(extra)) as Record<string, unknown>;

const flag = (id: string, extra: Record<string, unknown> = {}) => ({
  id,
  long: id,
  description: "d",
  type: "boolean",
  ...extra,
});

const command = (name: string, extra: Record<string, unknown> = {}) => ({
  id: name,
  name,
  description: "d",
  ...extra,
});

const many = <T>(n: number, make: (i: number) => T): T[] =>
  Array.from({ length: n }, (_, i) => make(i));

/** `depth` commands, one inside the next. Built from the inside out. */
function nestedCommands(depth: number): Record<string, unknown>[] {
  let commands: Record<string, unknown>[] = [];
  for (let i = depth; i > 0; i--) commands = [command(`c${i}`, { commands })];
  return commands;
}

describe("the default limits are the contract's (section 4)", () => {
  it("names each number", () => {
    expect([
      DEFAULT_LIMITS.maxSpecBytes,
      DEFAULT_LIMITS.maxJsonDepth,
      DEFAULT_LIMITS.maxCommandDepth,
      DEFAULT_LIMITS.maxCommands,
      DEFAULT_LIMITS.maxFlagsPerScope,
      DEFAULT_LIMITS.maxFlags,
      DEFAULT_LIMITS.maxArgs,
      DEFAULT_LIMITS.maxArgBytes,
      DEFAULT_LIMITS.maxArgvBytes,
      DEFAULT_LIMITS.maxDiagnostics,
    ]).toEqual([262144, 32, 8, 512, 256, 2048, 4096, 32768, 1048576, 16]);
    expect(Object.isFrozen(DEFAULT_LIMITS)).toBe(true);
  });

  it("refuses an override that would turn a limit off by accident", () => {
    for (const bad of [0, -1, 1.5, Number.NaN, Infinity]) {
      expect(() => resolveLimits({ maxArgs: bad })).toThrow(CliBuilderError);
    }
    expect(() => resolveLimits({ maxArg: 5 } as never)).toThrow(CliBuilderError);
    expect(() => resolveLimits({ maxCommandDepth: 100000 })).toThrow(CliBuilderError);
    expect(resolveLimits({ maxArgs: undefined }).maxArgs).toBe(4096);
    expect(resolveLimits({ maxArgs: 5 }).maxArgs).toBe(5);
  });

  it("counts UTF-8 bytes", () => {
    expect(utf8Length("a\u00e9\u20ac\u{1F600}", 100)).toBe(1 + 2 + 3 + 4);
    expect(utf8Length("abcdef", 2)).toBe(6);
  });
});

describe("spec size and counts are limited (CWE-400)", () => {
  it("refuses text above 262144 bytes before parsing it", () => {
    const text = specText() + " ".repeat(262144);
    expect(limitError(text).code).toBe("SPEC_TOO_LARGE");
    expect(validateSpecText(text).valid).toBe(false);
    const atLimit = specText().padEnd(262144, " ");
    expect(validateSpecText(atLimit).valid).toBe(true);
  });

  it("reads no more of a spec file than the limit and one byte", () => {
    const path = fileURLToPath(new URL("./fixtures/valid-spec.json", import.meta.url));
    expect(readSpecFile(path, 10).length).toBe(11);
    expect(readSpecFile(path).length > 11).toBe(true);
    const message = specMessage(() =>
      new SpecLoader(path, { limits: { maxSpecBytes: 10 } }).load(),
    );
    expect(message).toContain("more than 10 bytes");
  });

  const cases: Array<[string, keyof Limits, Record<string, unknown>]> = [
    ["flags in one list", "maxFlagsPerScope", { flags: many(257, (i) => flag(`f${i}`)) }],
    [
      "flags in one effective scope",
      "maxFlagsPerScope",
      {
        global_flags: many(200, (i) => flag(`g${i}`)),
        commands: [command("c", { flags: many(57, (i) => flag(`f${i}`)) })],
      },
    ],
    [
      "flags in all",
      "maxFlags",
      { commands: many(9, (c) => command(`c${c}`, { flags: many(256, (i) => flag(`f${i}`)) })) },
    ],
    ["commands", "maxCommands", { commands: many(513, (i) => command(`c${i}`)) }],
    [
      "arguments",
      "maxArgumentsPerScope",
      { arguments: many(33, (i) => ({ id: `a${i}`, name: "A", description: "d", type: "string" })) },
    ],
    [
      "enum values",
      "maxEnumValues",
      { flags: [flag("e", { type: "enum", enum_values: many(65, (i) => `v${i}`) })] },
    ],
    [
      "command aliases",
      "maxAliases",
      { commands: [command("c", { aliases: many(17, (i) => `a${i}`) })] },
    ],
    ["long aliases", "maxAliases", { flags: [flag("f", { long_aliases: many(17, (i) => `a${i}`) })] }],
    ["references", "maxIdReferences", { flags: [flag("f", { requires: many(65, () => "f") })] }],
    [
      "group members",
      "maxIdReferences",
      { mutually_exclusive_groups: [{ id: "g", flag_ids: many(65, () => "f") }] },
    ],
    [
      "exclusive groups",
      "maxExclusiveGroups",
      { mutually_exclusive_groups: many(33, (i) => ({ id: `g${i}`, flag_ids: [] })) },
    ],
    ["name bytes", "maxNameBytes", { flags: [flag("f", { long: "a".repeat(65) })] }],
    ["command name bytes", "maxNameBytes", { commands: [command("a".repeat(65))] }],
    ["string bytes", "maxStringBytes", { flags: [flag("f", { description: "a".repeat(1025) })] }],
    ["key bytes", "maxStringBytes", { ["k".repeat(1025)]: 1 }],
  ];
  for (const [what, limit, extra] of cases) {
    it(`refuses too many ${what}`, () => {
      const error = limitError(specObject(extra));
      expect(error.limit).toBe(limit);
      expect(error.code).toBe("SPEC_LIMIT_EXCEEDED");
    });
  }

  it("lets a caller raise a limit", () => {
    const spec = specObject({ flags: many(300, (i) => flag(`f${i}`)) });
    expect(
      validateSpecObject(spec, { limits: { maxFlagsPerScope: 300, maxFlags: 300 } }).valid,
    ).toBe(true);
  });
});

describe("deep specs get a typed error, not a stack overflow (CWE-674)", () => {
  it("loads commands 8 deep and refuses 9", () => {
    expect(validateSpecObject(specObject({ commands: nestedCommands(8) })).valid).toBe(true);
    const error = limitError(specObject({ commands: nestedCommands(9) }));
    expect([error.code, error.limit]).toEqual(["SPEC_TOO_DEEP", "maxCommandDepth"]);
  });

  it("refuses 100000 nested commands given as an object", () => {
    const spec = { ...specObject({}), commands: nestedCommands(100000) };
    const error = limitError(spec, { maxSpecBytes: 10_000_000 });
    expect(error.code).toBe("SPEC_TOO_DEEP");
  });

  it("refuses 100000 nested commands given as text", () => {
    // Written by hand: JSON.stringify would itself overflow on this.
    const open = '{"id":"c","name":"c","description":"d","commands":[';
    const text =
      specText().slice(0, -1) +
      ',"commands":[' +
      open.repeat(100000) +
      "]}".repeat(100000) +
      "]}";
    expect(limitError(text).code).toBe("SPEC_TOO_LARGE");
    expect(limitError(text, { maxSpecBytes: 10_000_000 }).code).toBe("SPEC_TOO_DEEP");
  });

  it("refuses a 100000-deep default value and an object that contains itself", () => {
    let deep: unknown = "x";
    for (let i = 0; i < 100000; i++) deep = [deep];
    expect(limitError({ ...specObject({}), x: deep }).code).toBe("SPEC_TOO_DEEP");
    const cycle: unknown[] = [];
    cycle.push(cycle);
    expect(limitError({ ...specObject({}), x: cycle }).code).toBe("SPEC_TOO_DEEP");
  });

  it("refuses a hand-built object with more values than a spec could hold", () => {
    const shared = many(100, () => 1);
    const spec = { ...specObject({}), x: many(100, () => shared) };
    expect(limitError(spec, { maxSpecBytes: 1000 }).code).toBe("SPEC_TOO_LARGE");
  });
});

const PARSER_SPEC = specText({
  flags: many(200, (i) => flag(`flag-number-${i}`)),
  arguments: [
    { id: "rest", name: "R", description: "d", type: "string", variadic: true, required: false },
  ],
});

/** Parse with a counter on the suggestion work. */
function metered(args: string[], limits?: Partial<Limits>) {
  let cells = 0;
  const parser = new CoreParser(new CoreSpecLoader(PARSER_SPEC), ["t", ...args], {
    limits,
    onSuggestionWork: (n) => {
      cells += n;
    },
  });
  return { error: parseErrors(() => parser.parse()), cells: () => cells };
}

describe("a long or bad command line costs bounded work (CWE-400)", () => {
  it("refuses a 100000-character unknown flag with a typed error", () => {
    const { error, cells } = metered([`--${"a".repeat(100000)}`]);
    expect(error.errors.map((e) => e.errorType)).toEqual(["argv_limit_exceeded"]);
    expect(cells()).toBe(0);
    expect(error.message.length < 100).toBe(true);
  });

  it("offers it no suggestion even when the caller admits it", () => {
    const { error, cells } = metered([`--${"a".repeat(100000)}`], { maxArgBytes: 200000 });
    expect(error.errors.map((e) => e.errorType)).toEqual(["unknown_flag"]);
    expect(cells()).toBe(0);
  });

  it("refuses 40000 unknown flags with a typed error", () => {
    const args = many(40000, () => "--flag-numbr-1");
    const { error, cells } = metered(args);
    expect(error.errors[0].errorType).toBe("argv_limit_exceeded");
    expect(cells()).toBe(0);
  });

  it("works out at most 16 suggestions for 40000 admitted unknown flags", () => {
    for (const spelling of ["--flag-numbr-1", "-flag-numbr-1x"]) {
      const { error, cells } = metered(many(40000, () => spelling), { maxArgs: 40000 });
      expect(error.errors.length).toBe(16);
      expect(error.truncated).toBe(true);
      expect(error.message).toContain("more errors are not shown");
      // 40000 bad flags cost exactly what 16 do.
      const sixteen = metered(many(16, () => spelling), { maxArgs: 40000 }).cells();
      expect(cells()).toBe(sixteen);
    }
  });

  it("compares no more than maxSuggestionCandidates names", () => {
    // Near no name, so every name of a similar length is compared.
    const typed = [`--${"z".repeat(14)}`];
    const all = metered(typed).cells();
    const some = metered(typed, { maxSuggestionCandidates: 20 }).cells();
    expect(some > 0 && some < all / 4).toBe(true);
  });

  it("limits the bytes of all arguments together", () => {
    const { error } = metered(many(40, () => "a".repeat(32768)));
    expect(error.errors[0].message).toContain("in all");
  });

  it("reports at most 16 problems from positional values and constraints", () => {
    const spec = specText({
      arguments: [{ id: "n", name: "N", description: "d", type: "integer", variadic: true }],
    });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", ...many(100, () => "x")]).parse(),
    );
    expect(error.errors.length).toBe(16);
    expect(error.truncated).toBe(true);
  });

  it("preserves legacy dependency traversal at the diagnostic cap", () => {
    const ids = many(18, (index) => `dependency-${index + 1}`);
    const dependencies = ids.map((id) => flag(id));
    for (const requires of [ids, [...ids].reverse()]) {
      const spec = specText({ flags: [flag("start", { requires }), ...dependencies] });
      const error = parseErrors(() =>
        new CoreParser(new CoreSpecLoader(spec), ["t", "--start"]).parse(),
      );
      expect(error.truncated).toBe(true);
      expect(error.errors.map(({ errorType, message }) => ({ errorType, message }))).toEqual(
        requires.slice(0, 16).map((id) => ({
          errorType: "missing_dependency_flag",
          message: `--start requires --${id}`,
        })),
      );
    }
  });

  it("survives 200000 bad values when the caller admits that many", () => {
    // Spreading a list that long into `push(...list)` overflows the stack.
    const spec = specText({
      arguments: [{ id: "n", name: "N", description: "d", type: "integer", variadic: true }],
    });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", ...many(200000, () => "x")], {
        limits: { maxArgs: 200000 },
      }).parse(),
    );
    expect(error.errors.length).toBe(16);
    expect(error.truncated).toBe(true);
  });

  it("is linear on one long stack of flags", () => {
    const spec = specText({ flags: [flag("v", { short: "v" })] });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", `-${"v".repeat(32000)}`]).parse(),
    );
    expect(error.errors.length).toBe(16);
  });
});

// ---------------------------------------------------------------------------
// CWE-209: errors do not echo what was typed
// ---------------------------------------------------------------------------

/** ESC, a newline and a right-to-left override, between ordinary letters. */
const NASTY = "a\u001b[2J\nb\u202ec";

const TYPED_SPEC = specText({
  flags: [
    { id: "n", long: "int", short: "n", description: "d", type: "integer" },
    { id: "f", long: "float", description: "d", type: "float" },
    { id: "e", long: "enum", description: "d", type: "enum", enum_values: ["on", "off"] },
    { id: "p", long: "file", description: "d", type: "file" },
    { id: "d", long: "dir", description: "d", type: "directory" },
  ],
});

/** The errors of parsing `args` against TYPED_SPEC with the given pathKind. */
function typedErrors(args: string[], pathKind?: () => PathKind): ParseErrors {
  return parseErrors(() =>
    new CoreParser(new CoreSpecLoader(TYPED_SPEC), ["t", ...args], { pathKind }).parse(),
  );
}

describe("errors do not echo typed values (CWE-209)", () => {
  const cases: Array<[string, string[], PathKind | undefined]> = [
    ["an integer", [`--int=${NASTY}`], undefined],
    ["an unsafe integer", ["--int", "9007199254740993"], undefined],
    ["a float", ["--float", NASTY], undefined],
    ["an enum value", ["--enum", NASTY], undefined],
    ["a missing file", ["--file", NASTY], "missing"],
    ["a missing directory", ["--dir", NASTY], "missing"],
    ["a wrong kind of path", ["--file", NASTY], "directory"],
    ["a path nothing can check", ["--file", NASTY], undefined],
  ];
  for (const [what, args, kind] of cases) {
    it(`keeps ${what} out of the message and in the value field`, () => {
      const error = typedErrors(args, kind && (() => kind));
      const typed = args[args.length - 1].replace("--int=", "");
      expect(error.errors[0].value).toBe(typed);
      expect(error.message.includes(typed)).toBe(false);
      expect(findUnsafe(error.message)).toBe(undefined);
    });
  }

  it("gives two different bad values the same message", () => {
    expect(typedErrors(["--int", "hunter2"]).message).toBe(
      typedErrors(["--int", "swordfish"]).message,
    );
  });

  for (const spelling of [`--${NASTY}`, `-${NASTY}`, "-\u001b"]) {
    it(`escapes the unknown flag ${JSON.stringify(spelling)}`, () => {
      const error = typedErrors([spelling]);
      expect(error.errors[0].errorType).toBe("unknown_flag");
      expect(error.errors[0].value).toBe(spelling);
      expect(findUnsafe(error.message)).toBe(undefined);
    });
  }

  it("names an unknown flag without its attached value", () => {
    const error = typedErrors(["--pasword=hunter2"]);
    expect(error.message).toBe("Unknown flag '--pasword'");
    expect(error.errors[0].value).toBe("--pasword=hunter2");
  });

  it("does not show a long unknown flag at all", () => {
    const error = typedErrors([`--${"s".repeat(1000)}`]);
    expect(error.message).toBe(
      "Unknown flag at argument 1 (name not shown; 1002 characters)",
    );
  });

  it("escapes an unknown command", () => {
    const spec = specText({
      parsing_mode: "subcommand_first",
      commands: [command("commit")],
    });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", NASTY]).parse(),
    );
    expect(error.message).toBe("Unknown command 'a\\u001b[2J\\nb\\u202ec'");
    expect(error.errors[0].value).toBe(NASTY);
  });

  it("escapes every unsafe character and leaves the rest", () => {
    const unsafe = [
      0, 9, 10, 13, 27, 127, 155, 0x61c, 0x200b, 0x200d, 0x200e, 0x2028, 0x202e,
      0x2060, 0x2069, 0xfeff, 0xe0041,
    ].map((c) => String.fromCodePoint(c));
    for (const char of unsafe) {
      expect(findUnsafe(`x${char}y`) === undefined).toBe(false);
      expect(findUnsafe(escapeText(`x${char}y`))).toBe(undefined);
    }
    expect(findUnsafe("\u001b")).toBe("U+001B");
    expect(escapeText("\t\r\n")).toBe("\\t\\r\\n");
    const safe = "plain \u00e9 \u2013 \u{1F600}";
    expect(escapeText(safe)).toBe(safe);
    expect(quoteTyped("--x", 66)).toBe("'--x'");
  });
});

// ---------------------------------------------------------------------------
// CWE-150: spec strings cannot drive a terminal
// ---------------------------------------------------------------------------

/** One of each family: C0, DEL, C1, bidi, zero-width. */
const UNSAFE_SAMPLES: Array<[string, string]> = [
  ["ESC", "\u001b"],
  ["a newline", "\n"],
  ["DEL", "\u007f"],
  ["a C1 control", "\u009b"],
  ["a right-to-left override", "\u202e"],
  ["a zero-width space", "\u200b"],
];

describe("spec strings with terminal controls are refused at load (CWE-150)", () => {
  const places: Array<[string, (bad: string) => Record<string, unknown>]> = [
    ["the name", (bad) => ({ name: bad })],
    ["the version", (bad) => ({ version: `1${bad}` })],
    ["a description", (bad) => ({ description: bad })],
    ["a flag id", (bad) => ({ flags: [flag(`a${bad}`)] })],
    ["a value_name", (bad) => ({ flags: [flag("f", { type: "string", value_name: bad })] })],
    ["a command name", (bad) => ({ commands: [command(`c${bad}`)] })],
    ["an enum value", (bad) => ({ flags: [flag("e", { type: "enum", enum_values: [bad] })] })],
    ["a key nothing reads", (bad) => ({ [`k${bad}`]: 1 })],
  ];
  for (const [place, make] of places) {
    it(`refuses one in ${place}, without repeating it`, () => {
      for (const [, bad] of UNSAFE_SAMPLES) {
        const result = validateSpecObject({ ...specObject({}), ...make(bad) });
        expect(result.valid).toBe(false);
        expect(findUnsafe(result.errors[0])).toBe(undefined);
        expect(result.errors[0]).toContain("U+");
      }
    });
  }

  it("throws a SpecUnsafeTextError naming the place", () => {
    const loader = new CoreSpecLoader(specText({ flags: [flag("f", { description: "\u001b]0;x\u0007" })] }));
    expect(() => loader.load()).toThrow(SpecUnsafeTextError);
    expect(specMessage(() => loader.load())).toContain("flags.0.description");
  });

  it("allows TAB, LF and CR in a default, and help writes them out", () => {
    const spec = new CoreSpecLoader(
      specText({ flags: [flag("sep", { type: "string", default: "\t\r\n" })] }),
    ).load();
    expect(new HelpGenerator(spec, []).generate()).toContain("[default: \\t\\r\\n]");
    const listed = specObject({ flags: [flag("s", { type: "string", default: ["a\tb"] })] });
    expect(validateSpecObject(listed).valid).toBe(true);
  });

  it("still refuses ESC in a default", () => {
    const spec = specObject({ flags: [flag("s", { type: "string", default: "\u001b" })] });
    expect(validateSpecObject(spec).valid).toBe(false);
  });

  it("escapes help and version from a spec built by hand", () => {
    const loaded = new CoreSpecLoader(specText({ version: "1" })).load();
    const spec = { ...loaded, description: "d\u001b[2J\u202e", version: "1\u001b" };
    const help = new CoreParser(spec, ["t", "--help"]).parse() as { text: string };
    expect(findUnsafe(help.text.replaceAll("\n", ""))).toBe(undefined);
    expect(help.text).toContain("d\\u001b[2J\\u202e");
    const version = new CoreParser(spec, ["t", "--version"]).parse();
    expect(version).toEqual({ version: "1\\u001b" });
  });

  it("escapes a command path given to the help generator", () => {
    const spec = new CoreSpecLoader(specText()).load();
    const text = new HelpGenerator(spec, ["x\u001b"]).generate();
    expect(findUnsafe(text.replaceAll("\n", ""))).toBe(undefined);
  });

  it("escapes a spec file path in the load error", () => {
    const message = specMessage(() => new SpecLoader("/no/\u001b").load());
    expect(findUnsafe(message)).toBe(undefined);
  });
});

// ---------------------------------------------------------------------------
// CWE-209: a value typed onto the flag itself is still a value
// ---------------------------------------------------------------------------

describe("attached values are not echoed (CWE-209)", () => {
  const spec = specText({
    flags: [flag("pass", { short: "p", long: "password", type: "string" })],
  });
  const reject = (...args: string[]) =>
    parseErrors(() => new CoreParser(new CoreSpecLoader(spec), ["t", ...args]).parse());

  const singles: Array<[string, string]> = [
    ["-Phunter2", "'-P'"],
    // A suggestion comes from the spec, so it may follow.
    ["-Xpassword=hunter2", "'-X'. Did you mean '--password'?"],
    ["-token=abc123", "'-t'"],
    ["-\u{1F600}hunter2", "'-\u{1F600}'"],
  ];
  for (const [typed, shown] of singles) {
    it(`names only the first character of ${JSON.stringify(typed)}`, () => {
      const error = reject(typed);
      expect(error.message).toBe(`Unknown flag ${shown}`);
      expect(error.errors[0].value).toBe(typed);
    });
  }

  it("does not quote a long flag that is near no declared one", () => {
    const error = reject("--passwordhunter2");
    expect(error.message).toBe(
      "Unknown flag at argument 1 (name not shown; 17 characters)",
    );
    expect(error.errors[0].value).toBe("--passwordhunter2");
  });

  it("quotes a long flag that a suggestion explains", () => {
    expect(reject("--pasword").message).toBe(
      "Unknown flag '--pasword'. Did you mean '--password'?",
    );
  });

  it("cuts a long flag at the first =", () => {
    const error = reject("--zzzzzzzz=hunter2=x");
    expect(error.message).toBe("Unknown flag '--zzzzzzzz'");
    expect(error.errors[0].value).toBe("--zzzzzzzz=hunter2=x");
  });

  const commands = specText({
    parsing_mode: "subcommand_first",
    commands: [command("commit")],
  });
  const rejectCommand = (...args: string[]) =>
    parseErrors(() =>
      new CoreParser(new CoreSpecLoader(commands), ["t", ...args]).parse(),
    );

  for (const args of [
    ["--pasword", "hunter2"],
    ["--pasword", "--", "hunter2"],
    ["-x", "commjt"],
  ]) {
    it(`does not quote a command after an unknown flag: ${args.join(" ")}`, () => {
      const error = rejectCommand(...args);
      const last = error.errors[error.errors.length - 1];
      expect(last.errorType).toBe("unknown_command");
      expect(last.message).toBe(
        `Unknown command at argument ${args.length} (not shown: it follows an unknown flag)`,
      );
      expect(last.suggestion).toBe(undefined);
      expect(last.value).toBe(args[args.length - 1]);
      expect(error.message.includes("hunter2")).toBe(false);
    });
  }

  it("cuts a quoted command at the first =", () => {
    const error = rejectCommand("password=hunter2");
    expect(error.message).toBe("Unknown command 'password'");
    expect(error.errors[0].value).toBe("password=hunter2");
  });
});

// ---------------------------------------------------------------------------
// CWE-400: positional diagnostics are bounded as they are made
// ---------------------------------------------------------------------------

describe("positional diagnostics are not all built and then dropped (CWE-400)", () => {
  /** 64 enum values of about 1000 bytes each. */
  const values = many(64, (i) => `v${i}-${"x".repeat(1000)}`);

  const variadic = (type: string, extra: Record<string, unknown> = {}) =>
    specText({
      arguments: [
        { id: "a", name: "A", description: "d", type, variadic: true, ...extra },
      ],
    });

  it("keeps the whole message small however long the enum is", () => {
    const spec = variadic("enum", { enum_values: values });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", ...many(4096, () => "bad")]).parse(),
    );
    expect(error.errors.length).toBe(16);
    expect(error.truncated).toBe(true);
    expect(error.message.length < 16 * 400).toBe(true);
    expect(error.message).toContain("(64 values)");
  });

  it("shortens the enum list in a flag's error too", () => {
    const spec = specText({
      flags: [flag("e", { type: "enum", enum_values: values })],
    });
    const error = parseErrors(() =>
      new CoreParser(new CoreSpecLoader(spec), ["t", "--e=bad"]).parse(),
    );
    expect(error.message.length < 400).toBe(true);
  });

  it("stops working on values once the list of errors is full", () => {
    let asked = 0;
    const parser = new CoreParser(
      new CoreSpecLoader(variadic("file")),
      ["t", ...many(4096, () => "x")],
      {
        pathKind: () => {
          asked += 1;
          return "missing";
        },
      },
    );
    const error = parseErrors(() => parser.parse());
    expect(error.truncated).toBe(true);
    expect(asked).toBe(17); // 16 to report, and one more to know there were more
  });

  it("takes the maximum as an option of the resolver", () => {
    const argDefs = new CoreSpecLoader(variadic("integer")).load().arguments;
    const bad = many(100, () => "x");
    expect(new CoreResolver(argDefs).resolve(bad, {}, ["t"]).errors.length).toBe(100);
    expect(
      new CoreResolver(argDefs, { maxErrors: 3 }).resolve(bad, {}, ["t"]).errors.length,
    ).toBe(3);
  });
});

// ---------------------------------------------------------------------------
// CWE-407: the cycle search does not repeat the global flags for every command
// ---------------------------------------------------------------------------

describe("loading is not quadratic in global flags and commands (CWE-407)", () => {
  /** 192 global flags, each requiring up to 64 later ones: a large DAG. */
  const globals = many(192, (i) =>
    flag(`g${i}`, {
      requires: many(Math.min(64, 191 - i), (j) => `g${i + 1 + j}`),
    }),
  );
  const globalEdges = globals.reduce((n, f) => n + (f as { requires?: string[] }).requires!.length, 0);

  it("searches the global edges once, however many commands there are", () => {
    const commands = many(100, (i) =>
      command(`c${i}`, { flags: [flag("own", { requires: ["g0"] }), flag("two", { requires: ["own"] })] }),
    );
    let edges = 0;
    new CoreSpecLoader(specText({ global_flags: globals, commands }), {
      onGraphEdges: (n) => {
        edges += n;
      },
    }).load();
    // The global edges once, plus the one edge inside each command.
    expect(edges).toBe(globalEdges + 100);
  });

  const cycle = [flag("x", { requires: ["y"] }), flag("y", { requires: ["x"] })];

  it("still finds a cycle among a command's own flags", () => {
    const spec = specObject({ global_flags: [flag("g")], commands: [command("c", { flags: cycle })] });
    expect(validateSpecObject(spec).errors[0]).toContain("Circular requires");
  });

  it("still finds a cycle among global flags that commands inherit", () => {
    const spec = specObject({ global_flags: cycle, commands: [command("c")] });
    expect(validateSpecObject(spec).errors[0]).toContain("Circular requires");
  });

  it("still finds a command flag that requires itself", () => {
    const own = [flag("x", { requires: ["x"] })];
    const spec = specObject({ commands: [command("c", { flags: own })] });
    expect(validateSpecObject(spec).errors[0]).toContain("requires itself");
  });
});

// ---------------------------------------------------------------------------
// A spec value of the wrong type is a SpecError, never a TypeError
// ---------------------------------------------------------------------------

/** Valid JSON that throws "Cannot convert object to primitive value" if used as text. */
const UNPRINTABLE = { toString: 1 };

describe('a {"toString": 1} in a spec is refused as a SpecError', () => {
  const places: Array<[string, Record<string, unknown>]> = [
    ["a flag type", { flags: [flag("f", { type: UNPRINTABLE })] }],
    ["a flag default", { flags: [flag("f", { type: "string", default: UNPRINTABLE })] }],
    ["a listed default", { flags: [flag("f", { type: "string", default: [UNPRINTABLE] })] }],
    [
      "an argument default",
      { arguments: [{ id: "a", name: "A", description: "d", type: "string", default: UNPRINTABLE }] },
    ],
    ["enum_values", { flags: [flag("f", { type: "enum", enum_values: ["a", UNPRINTABLE] })] }],
    ["conflicts_with", { flags: [flag("f", { conflicts_with: [UNPRINTABLE] })] }],
    ["requires", { flags: [flag("f", { requires: [UNPRINTABLE] })] }],
    ["required_unless", { flags: [flag("f", { required_unless: [UNPRINTABLE] })] }],
    [
      "required_unless_flag",
      {
        arguments: [
          { id: "a", name: "A", description: "d", type: "string", required_unless_flag: [UNPRINTABLE] },
        ],
      },
    ],
    ["aliases", { commands: [command("c", { aliases: [UNPRINTABLE] })] }],
    ["group flag_ids", { mutually_exclusive_groups: [{ id: "g", flag_ids: [UNPRINTABLE] }] }],
  ];
  for (const [place, extra] of places) {
    it(`in ${place}`, () => {
      const loader = new CoreSpecLoader(specText(extra));
      expect(() => loader.load()).toThrow(SpecError);
    });
  }

  it("leaves strings, numbers, booleans and lists of them as defaults", () => {
    for (const value of ["s", 0, false, null, ["a", 1, true]]) {
      const spec = specObject({ flags: [flag("f", { type: "string", default: value })] });
      expect(validateSpecObject(spec).valid).toBe(true);
    }
  });

  it("shows any default of a hand-built spec in help, shortened", () => {
    const loaded = new CoreSpecLoader(specText({ flags: [flag("f", { type: "string" })] })).load();
    const help = (value: unknown) =>
      new HelpGenerator(
        { ...loaded, flags: [{ ...loaded.flags[0], default: value }] },
        [],
      ).generate();
    const cycle: unknown[] = [];
    cycle.push(cycle);
    expect(help(UNPRINTABLE)).toContain('[default: {"toString":1}]');
    expect(help(["a", "b"])).toContain('[default: ["a","b"]]');
    expect(help(10)).toContain("[default: 10]");
    expect(help("plain")).toContain("[default: plain]");
    expect(help(cycle)).toContain("[default: (cannot be shown)]");
    expect(help(() => 1)).toContain("[default: (cannot be shown)]");
    expect(help(many(1000, () => "abc")).length < 1000).toBe(true);
    expect(help("y".repeat(100000)).length < 2000).toBe(true);
  });
});

// ---------------------------------------------------------------------------
// CWE-150: invisible characters and lone surrogates
// ---------------------------------------------------------------------------

describe("invisible characters are refused and escaped (CWE-150)", () => {
  // One of each family a terminal or a reader cannot see.
  const invisible = [
    0x00ad, 0x034f, 0x115f, 0x1160, 0x17b4, 0x180e, 0x3164, 0xfe00, 0xfe0f,
    0xffa0, 0xfff0, 0xfff9, 0xfffb, 0x1d173, 0xe0100, 0xd800, 0xdfff,
  ];
  for (const code of invisible) {
    const hex = `U+${code.toString(16).toUpperCase().padStart(4, "0")}`;
    it(`refuses and escapes ${hex}`, () => {
      const bad = `a${String.fromCodePoint(code)}b`;
      expect(findUnsafe(bad)).toBe(hex);
      expect(escapeText(bad)).toBe(`a\\u${code.toString(16).padStart(4, "0")}b`);
      expect(validateSpecObject(specObject({ description: bad })).valid).toBe(false);
    });
  }

  it("leaves a surrogate pair and combining accents alone", () => {
    const fine = "\u{1F600} e\u0301 \u{10000}";
    expect(findUnsafe(fine)).toBe(undefined);
    expect(escapeText(fine)).toBe(fine);
  });

  it("counts a lone surrogate as the 3 bytes its replacement takes", () => {
    expect(utf8Length("\ud800", 100)).toBe(3);
    expect(utf8Length("\udc00", 100)).toBe(3);
    expect(utf8Length("\udc00\ud800", 100)).toBe(6);
    expect(utf8Length("\ud800x", 100)).toBe(4);
    expect(utf8Length("\ud83d\ude00", 100)).toBe(4);
  });
});
