/**
 * wrong-results.test.ts — regression tests for the "Wrong results" list of
 * GitHub issue #22609.
 *
 * Each `describe` block is one bug. Its comment states what the package did
 * before the fix, so a reader can see what the assertion is guarding against.
 * The expected behaviour is the one in the Warrant contract,
 * `code/specs/contracts/cli-builder/cli-builder.warrant`.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { Parser } from "@coding-adventures/cli-builder/src/parser.js";
import { SpecLoader } from "@coding-adventures/cli-builder/src/spec-loader.js";
import { FlagValidator } from "@coding-adventures/cli-builder/src/flag-validator.js";
import { PositionalResolver } from "@coding-adventures/cli-builder/src/positional-resolver.js";
import { ParseErrors, SpecError } from "@coding-adventures/cli-builder/src/errors.js";
import { validateSpecObject } from "@coding-adventures/cli-builder/src/validate.js";
import type {
  CliSpec,
  FlagDef,
  HelpResult,
  ParseResult,
} from "@coding-adventures/cli-builder/src/types.js";

// ---------------------------------------------------------------------------
// Small builders, so each test shows only what matters to it
// ---------------------------------------------------------------------------

type Raw = Record<string, unknown>;

/** A flag whose long name is its id; `extra` overrides or adds fields. */
const flag = (id: string, type: string, extra: Raw = {}): Raw => ({
  id,
  long: id,
  description: "d",
  type,
  ...extra,
});

const command = (name: string, extra: Raw = {}): Raw => ({
  id: name,
  name,
  description: "d",
  ...extra,
});

const argument = (id: string, extra: Raw = {}): Raw => ({
  id,
  display_name: id.toUpperCase(),
  description: "d",
  type: "string",
  required: false,
  ...extra,
});

const load = (extra: Raw): CliSpec =>
  new SpecLoader("(test)").loadFromObject({
    cli_builder_spec_version: "1.0",
    name: "t",
    description: "d",
    ...extra,
  });

const parse = (spec: CliSpec, ...args: string[]): ParseResult =>
  new Parser(spec, ["t", ...args]).parse() as ParseResult;

/** The `errorType`s of a rejected parse, in order. */
const problems = (spec: CliSpec, ...args: string[]): string[] => {
  try {
    new Parser(spec, ["t", ...args]).parse();
  } catch (e) {
    if (e instanceof ParseErrors) return e.errors.map((x) => x.errorType);
    throw e;
  }
  return [];
};

/** A spec must be refused with a SpecError, not with some other exception. */
const refused = (extra: Raw): string => {
  try {
    load(extra);
  } catch (e) {
    if (e instanceof SpecError) return e.message;
    throw e;
  }
  return "loaded";
};

describe("repeatable and variadic defaults (D11 and D12)", () => {
  it("copies a variadic list default without nesting it", () => {
    const spec = load({ arguments: [argument("items", { variadic: true, default: [".", "base"] })] });
    const defaults = parse(spec).arguments["items"] as string[];
    expect(defaults).toEqual([".", "base"]);
    defaults.push("changed");
    expect(parse(spec).arguments["items"]).toEqual([".", "base"]);
    expect(parse(spec, "actual").arguments["items"]).toEqual(["actual"]);
  });

  it("keeps scalar and missing variadic defaults compatible", () => {
    const scalar = load({ arguments: [argument("items", { variadic: true, default: "." })] });
    const missing = load({ arguments: [argument("items", { variadic: true })] });
    expect(parse(scalar).arguments["items"]).toEqual(["."]);
    expect(parse(missing).arguments["items"]).toEqual([]);
  });

  it("rejects wrong-typed entries in list defaults before parsing", () => {
    for (const [type, value] of [
      ["integer", ["wrong-type"]],
      ["integer", [1.5]],
      ["float", ["1.5"]],
      ["float", [Infinity]],
      ["boolean", [null]],
      ["enum", ["unknown"]],
      ["enum", [1]],
      ["path", [""]],
    ] as const) {
      const options = { default: value, enum_values: ["allowed"] };
      expect(() => load({ flags: [flag("list", type, { ...options, repeatable: true })] }))
        .toThrow(`default entries must match type "${type}"`);
      expect(() => load({ arguments: [argument("list", { ...options, type, variadic: true })] }))
        .toThrow(`default entries must match type "${type}"`);
    }
  });

  it("bounds declared list length and rejects empty slots in object specs", () => {
    const makeSpec = (value: unknown[]) => ({
      cli_builder_spec_version: "1.0", name: "t", description: "d",
      flags: [flag("list", "string", { repeatable: true, default: value })],
    });
    const loader = new SpecLoader("(test)", { limits: { maxSpecBytes: 64 } });
    expect(() => loader.loadFromObject(makeSpec(new Array(65)))).toThrow("exceeds the spec value budget");
    const partial = new Array<string>(2);
    partial[1] = "existing";
    expect(() => loader.loadFromObject(makeSpec(partial))).toThrow("must not contain empty slots");
  });

  it("uses typed list defaults without calling the path service", () => {
    const paths = ["/base"];
    const spec = load({ flags: [
      flag("source", "file", { repeatable: true, default: paths }),
      flag("mode", "enum", { repeatable: true, enum_values: ["on"], default: ["on"] }),
      flag("rate", "float", { repeatable: true, default: [1.5] }),
      flag("on", "boolean", { repeatable: true, default: [false, true] }),
    ], arguments: [argument("count", { type: "integer", variadic: true, default: [2] })] });
    paths.push("/mutated");
    const result = parse(spec);
    expect(result.flags["source"]).toEqual(["/base"]);
    expect(result.flags["mode"]).toEqual(["on"]);
    expect(result.flags["rate"]).toEqual([1.5]);
    expect(result.flags["on"]).toEqual([false, true]);
    expect(result.arguments["count"]).toEqual([2]);
  });

  it("copies a repeatable flag default only when the flag is absent", () => {
    const spec = load({ flags: [flag("include", "string", { repeatable: true, default: ["base"] })] });
    const defaults = parse(spec).flags["include"] as string[];
    expect(defaults).toEqual(["base"]);
    defaults.push("changed");
    expect(parse(spec).flags["include"]).toEqual(["base"]);
    expect(parse(spec, "--include", "one", "--include", "two").flags["include"]).toEqual(["one", "two"]);
  });
});

// ---------------------------------------------------------------------------
// 1. One argument, one reading
// ---------------------------------------------------------------------------

/**
 * Before: routing and scanning were two passes that disagreed, so `-vm sub`
 * set m="sub" AND ran the `sub` command.
 */
describe("an argument used as a flag value is never also a command (#22609)", () => {
  const spec = load({
    global_flags: [
      flag("v", "boolean", { short: "v" }),
      flag("m", "string", { short: "m" }),
    ],
    commands: [command("sub")],
  });

  it("-vm sub gives m the value and routes nowhere", () => {
    const r = parse(spec, "-vm", "sub");
    expect(r.commandPath).toEqual(["t"]);
    expect(r.flags["m"]).toBe("sub");
    expect(r.flags["v"]).toBe(true);
  });

  it("the argument after a value can still be the command", () => {
    const r = parse(spec, "--m", "sub", "sub");
    expect(r.commandPath).toEqual(["t", "sub"]);
    expect(r.flags["m"]).toBe("sub");
  });

  it("a value-taking flag of a command cannot swallow a routed token", () => {
    // Before: `--x sub` routed to sub and also gave x the value "sub".
    const nested = load({
      commands: [command("sub", { flags: [flag("x", "string")] })],
    });
    expect(problems(nested, "--x", "sub")).toContain("unknown_flag");
  });

  it("a root flag typed before a command is refused, not carried into it", () => {
    const scoped = load({
      flags: [flag("root", "boolean")],
      commands: [command("sub")],
    });
    expect(problems(scoped, "--root", "sub")).toEqual(["unknown_flag"]);
  });

  it("a global flag typed before a non-inheriting command is refused", () => {
    const scoped = load({
      global_flags: [flag("g", "boolean")],
      commands: [command("sub", { inherit_global_flags: false })],
    });
    expect(problems(scoped, "--g", "sub")).toEqual(["unknown_flag"]);
  });

  it("help shows the command named after --help", () => {
    const r = new Parser(spec, ["t", "--help", "sub"]).parse() as HelpResult;
    expect(r.commandPath).toEqual(["t", "sub"]);
  });

  it("a lone dash is a positional, so no command follows it", () => {
    const withArgs = load({
      arguments: [argument("a", { variadic: true })],
      commands: [command("sub")],
    });
    expect(parse(withArgs, "-", "sub").commandPath).toEqual(["t"]);
  });
});

// ---------------------------------------------------------------------------
// 2. Commands after an optional-enum flag
// ---------------------------------------------------------------------------

/** Before: `-c sub` and `--c off sub` failed with too_many_arguments. */
describe("a command after an optional-enum flag is found (#22609)", () => {
  const spec = load({
    global_flags: [
      flag("c", "enum", {
        short: "c",
        single_dash_long: "co",
        enum_values: ["on", "off"],
        default_when_present: "on",
      }),
      flag("v", "boolean", { short: "v" }),
    ],
    commands: [command("sub")],
  });

  const cases: Array<[string[], string]> = [
    [["-c", "sub"], "on"],
    [["--c", "sub"], "on"],
    [["--c", "off", "sub"], "off"],
    [["-co", "sub"], "on"],
    [["-co", "off", "sub"], "off"],
    [["-vc", "sub"], "on"],
    [["-vc", "off", "sub"], "off"],
  ];

  for (const [args, value] of cases) {
    it(`${args.join(" ")} routes to sub`, () => {
      const r = parse(spec, ...args);
      expect(r.commandPath).toEqual(["t", "sub"]);
      expect(r.flags["c"]).toBe(value);
    });
  }
});

// ---------------------------------------------------------------------------
// 3. Reserved names and prototype keys (CWE-1321)
// ---------------------------------------------------------------------------

/**
 * Before: ids `__proto__` and `constructor` reported "specified more than
 * once" on first use, because `{}` already "had" those keys.
 */
describe("prototype names cannot confuse the parse state (#22609)", () => {
  for (const name of ["__proto__", "constructor", "prototype"]) {
    it(`load refuses a flag id of ${name}`, () => {
      expect(refused({ flags: [flag(name, "boolean", { long: "x" })] })).toContain("reserved");
    });

    it(`load refuses a long name, argument id and command named ${name}`, () => {
      expect(refused({ flags: [flag("x", "boolean", { long: name })] })).toContain("reserved");
      expect(refused({ arguments: [argument(name)] })).toContain("reserved");
      expect(refused({ commands: [command(name)] })).toContain("reserved");
      expect(refused({ commands: [command("s", { aliases: [name] })] })).toContain("reserved");
    });
  }

  // A CliSpec can also be built by hand and given to Parser, FlagValidator or
  // PositionalResolver, so those must not trust the loader to have run.
  const handMade = (id: string): FlagDef => ({
    ...load({ flags: [flag("x", "string")] }).flags[0],
    id,
  });

  for (const id of ["__proto__", "constructor"]) {
    it(`a hand-built flag with id ${id} parses once, as an own property`, () => {
      const spec: CliSpec = { ...load({}), flags: [handMade(id)] };
      const r = parse(spec, "--x", "1");
      expect(Object.hasOwn(r.flags, id)).toBe(true);
      expect(r.flags[id]).toBe("1");
      expect(Object.getPrototypeOf(r.flags)).toBe(Object.prototype);
    });

    it(`an absent hand-built flag ${id} still appears with its default`, () => {
      const spec: CliSpec = { ...load({}), flags: [handMade(id)] };
      const r = parse(spec);
      expect(Object.hasOwn(r.flags, id)).toBe(true);
      expect(r.flags[id]).toBe(null);
    });

    it(`the validator does not see an inherited ${id} as present`, () => {
      const required = { ...handMade(id), required: true };
      const errors = new FlagValidator([required], []).validate({}, ["t"]);
      expect(errors.map((e) => e.errorType)).toEqual(["missing_required_flag"]);
    });

    it(`an argument with id ${id} keeps its value`, () => {
      const def = { ...load({ arguments: [argument("a")] }).arguments[0], id };
      const { result } = new PositionalResolver([def]).resolve(["v"], {}, ["t"]);
      expect(Object.hasOwn(result, id)).toBe(true);
      expect(result[id]).toBe("v");
    });

    it(`an inherited ${id} does not exempt an argument`, () => {
      const def = {
        ...load({ arguments: [argument("a", { required: true })] }).arguments[0],
        requiredUnlessFlag: [id],
      };
      const { errors } = new PositionalResolver([def]).resolve([], {}, ["t"]);
      expect(errors.map((e) => e.errorType)).toEqual(["missing_required_argument"]);
    });
  }
});

// ---------------------------------------------------------------------------
// 4. Duplicate spellings
// ---------------------------------------------------------------------------

/** Before: these loaded, and the second flag could never be reached. */
describe("two flags of one scope cannot share a spelling or an id (#22609)", () => {
  const two = (a: Raw, b: Raw): Raw => ({
    flags: [flag("a", "boolean", a), flag("b", "boolean", b)],
  });

  const clashes: Array<[string, Raw]> = [
    ["long names", two({ long: "x" }, { long: "x" })],
    ["short names", two({ short: "x" }, { short: "x" })],
    ["single-dash-long names", two({ single_dash_long: "xy" }, { single_dash_long: "xy" })],
    ["a short and a one-letter single-dash-long", two({ short: "x" }, { single_dash_long: "x" })],
    ["a long name and a long alias", two({ long: "x" }, { long_aliases: ["x"] })],
    ["a long alias repeating its own long name", two({ long: "x", long_aliases: ["x"] }, {})],
    ["a global and a root flag", {
      global_flags: [flag("g", "boolean", { short: "q" })],
      flags: [flag("f", "boolean", { short: "q" })],
    }],
    ["two global flags", {
      global_flags: [flag("g", "boolean", { long: "q" }), flag("h2", "boolean", { long: "q" })],
    }],
    ["a command flag and its parent's flag", {
      commands: [command("p", {
        flags: [flag("a", "boolean", { short: "x" })],
        commands: [command("c", { flags: [flag("b", "boolean", { short: "x" })] })],
      })],
    }],
    ["a user --help and the built-in", { flags: [flag("help", "boolean")] }],
    ["a user --version and the built-in", { version: "1", flags: [flag("version", "boolean")] }],
  ];

  for (const [what, spec] of clashes) {
    it(`refuses ${what}`, () => {
      expect(refused(spec)).toContain("ambiguous");
    });
  }

  it("refuses a command flag that reuses a global id", () => {
    expect(
      refused({
        global_flags: [flag("x", "boolean")],
        commands: [command("s", { flags: [flag("x", "boolean", { long: "y" })] })],
      }),
    ).toContain("Duplicate flag id");
  });

  it("allows the same spelling in two scopes that never meet", () => {
    const spec = load({
      flags: [flag("f", "boolean", { short: "f" })],
      commands: [
        command("a", { flags: [flag("f", "boolean", { short: "f" })] }),
        command("b", { flags: [flag("f", "boolean", { short: "f" })] }),
      ],
    });
    expect(parse(spec, "a", "-f").flags["f"]).toBe(true);
  });

  it("allows -h to be claimed, and --help or --version when the built-in is off", () => {
    const spec = load({
      builtin_flags: { help: false, version: false },
      version: "1",
      flags: [
        flag("h", "boolean", { short: "h", long: "help" }),
        flag("version", "boolean"),
      ],
    });
    expect(parse(spec, "--help", "--version").flags["h"]).toBe(true);
  });
});

// ---------------------------------------------------------------------------
// 5. requires cycles
// ---------------------------------------------------------------------------

/**
 * Before: a self-requiring flag threw a plain Error from directed-graph, and a
 * cycle among global flags loaded.
 */
describe("requires cycles are a SpecError (#22609)", () => {
  it("a flag that requires itself", () => {
    expect(refused({ flags: [flag("x", "boolean", { requires: ["x"] })] })).toContain(
      "Circular requires",
    );
  });

  it("a cycle among global flags", () => {
    expect(
      refused({
        global_flags: [
          flag("x", "boolean", { requires: ["y"] }),
          flag("y", "boolean", { requires: ["x"] }),
        ],
      }),
    ).toContain("Circular requires");
  });
});

// ---------------------------------------------------------------------------
// 6. Repeatable count flags
// ---------------------------------------------------------------------------

/** Before: a repeatable count flag was never "present", so nothing applied. */
describe("a repeatable count flag is present when counted (#22609)", () => {
  const spec = load({
    flags: [
      flag("c", "count", { repeatable: true, conflicts_with: ["b"] }),
      flag("b", "boolean"),
    ],
  });

  it("enforces its conflicts", () => {
    expect(problems(spec, "--c", "--b")).toEqual(["conflicting_flags"]);
  });

  it("is 0, like any count, when absent", () => {
    expect(parse(spec).flags["c"]).toBe(0);
    expect(parse(spec, "--c", "--c").flags["c"]).toBe(2);
  });
});

// ---------------------------------------------------------------------------
// 7. Value coercion
// ---------------------------------------------------------------------------

/**
 * Before: `--b=false` yielded the string "false", `--n=` yielded 0, `0x10`
 * yielded 16 and `Infinity` was a float.
 */
describe("values are not coerced by accident (#22609)", () => {
  const spec = load({
    version: "1",
    flags: [
      flag("b", "boolean"),
      flag("v", "count"),
      flag("n", "integer"),
      flag("f", "float"),
    ],
  });

  for (const arg of ["--b=false", "--b=", "--v=abc", "--version=x"]) {
    it(`${arg} is an unexpected value`, () => {
      expect(problems(spec, arg)).toEqual(["unexpected_value"]);
    });
  }

  for (const arg of ["--n=", "--n=  ", "--n= 5", "--n=0x10", "--n=1e3", "--n=1.0"]) {
    it(`${JSON.stringify(arg)} is not an integer`, () => {
      expect(problems(spec, arg)).toEqual(["invalid_value"]);
    });
  }

  for (const arg of ["--f=", "--f= ", "--f=Infinity", "--f=1e999", "--f=0x1", "--f=.", "--f=NaN"]) {
    it(`${JSON.stringify(arg)} is not a float`, () => {
      expect(problems(spec, arg)).toEqual(["invalid_value"]);
    });
  }

  it("decimal integers and floats still parse", () => {
    expect(parse(spec, "--n=-5").flags["n"]).toBe(-5);
    expect(parse(spec, "--n=+5").flags["n"]).toBe(5);
    for (const [text, value] of [["1", 1], ["-1.5", -1.5], [".5", 0.5], ["2.", 2], ["1e3", 1000], ["+1E-2", 0.01]] as const) {
      expect(parse(spec, `--f=${text}`).flags["f"]).toBe(value);
    }
  });
});

// ---------------------------------------------------------------------------
// 8. long_aliases and subcommand_first
// ---------------------------------------------------------------------------

/** Before: both were accepted by the format and silently ignored. */
describe("long_aliases resolve to the flag that declares them (#22609)", () => {
  const spec = load({
    flags: [
      flag("color", "boolean", { long_aliases: ["colour"] }),
      flag("out", "string", { long_aliases: ["output"] }),
    ],
  });

  it("a boolean alias", () => {
    expect(parse(spec, "--colour").flags["color"]).toBe(true);
  });

  it("an alias with an attached or a following value", () => {
    expect(parse(spec, "--output=a").flags["out"]).toBe("a");
    expect(parse(spec, "--output", "a").flags["out"]).toBe("a");
  });

  it("help lists the aliases, and a near miss suggests one", () => {
    const r = new Parser(spec, ["t", "--help"]).parse() as HelpResult;
    expect(r.text).toContain("--color, --colour");
    expect(r.text).toContain("--out <STRING>, --output <STRING>");
    try {
      parse(spec, "--colourr");
    } catch (e) {
      expect((e as ParseErrors).errors[0].suggestion).toBe("--colour");
    }
  });

  const bad: Array<[string, Raw]> = [
    ["is not a list", { long_aliases: "y" }],
    ["holds a non-string", { long_aliases: [1] }],
    ["holds an empty string", { long_aliases: [""] }],
    ["keeps its dashes", { long_aliases: ["--y"] }],
    ["holds an equals sign", { long_aliases: ["y=z"] }],
  ];
  for (const [what, extra] of bad) {
    it(`load refuses a long_aliases that ${what}`, () => {
      expect(refused({ flags: [flag("x", "boolean", extra)] })).toContain("long_aliases");
    });
  }

  it("load refuses aliases without a long name", () => {
    expect(
      refused({
        flags: [{ id: "x", short: "x", description: "d", type: "boolean", long_aliases: ["y"] }],
      }),
    ).toContain("long_aliases");
  });
});

describe("subcommand_first names an unknown command (#22609)", () => {
  const spec = load({
    parsing_mode: "subcommand_first",
    commands: [command("commit", { aliases: ["ci"], arguments: [argument("p")] })],
  });

  const rejection = (...args: string[]) => {
    try {
      parse(spec, ...args);
    } catch (e) {
      return (e as ParseErrors).errors;
    }
    return [];
  };

  it("suggests the closest command", () => {
    const [e] = rejection("comit");
    expect(e.errorType).toBe("unknown_command");
    expect(e.suggestion).toBe("commit");
  });

  it("offers no suggestion when nothing is close", () => {
    expect(rejection("zzzzzz")[0].suggestion).toBe(undefined);
  });

  it("refuses a positional even after --", () => {
    expect(rejection("--", "commit")[0].errorType).toBe("unknown_command");
  });

  it("accepts a command, an alias, and positionals after it", () => {
    expect(parse(spec, "ci", "comit").arguments["p"]).toBe("comit");
    expect(parse(spec).commandPath).toEqual(["t"]);
  });
});

// ---------------------------------------------------------------------------
// Edges of the shared helpers
// ---------------------------------------------------------------------------

describe("helpers cope with what a hand-built caller can pass", () => {
  it("a group naming no known flag is still reported", () => {
    const [error] = new FlagValidator([], [{ id: "g", flagIds: ["nope"], required: true }])
      .validate({}, ["t"]);
    expect(error.message).toBe("One of (unknown) is required");
  });

  it("validateSpecObject reports a thrown value that is not an Error", () => {
    const hostile = {
      get cli_builder_spec_version(): string {
        throw "boom";
      },
    };
    expect(validateSpecObject(hostile)).toEqual({ valid: false, errors: ["boom"] });
  });

  it("a stack with an unknown char is unknown as a whole", () => {
    const spec = load({ flags: [flag("a", "boolean", { short: "a" })] });
    expect(problems(spec, "-az")).toEqual(["unknown_flag"]);
    expect(problems(spec, "-za")).toEqual(["unknown_flag"]);
  });
});

// ---------------------------------------------------------------------------
// 9. Stacked short flags
// ---------------------------------------------------------------------------

/**
 * Before: in a stack that started with a boolean, the characters after a flag
 * that takes a value were dropped, and the NEXT argument became the value.
 * `-vmfoo bar` gave m="bar" and "foo" vanished.
 */
describe("in a stack, the first flag that takes a value takes the rest (#22609)", () => {
  const spec = load({
    flags: [
      flag("v", "boolean", { short: "v" }),
      flag("m", "string", { short: "m" }),
      flag("n", "integer", { short: "n" }),
    ],
    arguments: [argument("rest", { variadic: true })],
  });

  it("-vmfoo bar gives m the value foo and leaves bar positional", () => {
    const r = parse(spec, "-vmfoo", "bar");
    expect(r.flags["v"]).toBe(true);
    expect(r.flags["m"]).toBe("foo");
    expect(r.arguments["rest"]).toEqual(["bar"]);
    expect(r.explicitFlags).toEqual(["v", "m"]);
  });

  it("the rest is the value even when it spells other flags", () => {
    expect(parse(spec, "-vmvn").flags["m"]).toBe("vn");
  });

  it("the value is coerced like any attached value", () => {
    expect(parse(spec, "-vn5").flags["n"]).toBe(5);
    expect(problems(spec, "-vnx")).toEqual(["invalid_value"]);
  });

  it("a command can follow the stack", () => {
    const git = load({
      global_flags: [
        flag("v", "boolean", { short: "v" }),
        flag("m", "string", { short: "m" }),
      ],
      commands: [command("sub")],
    });
    const r = parse(git, "-vmfoo", "sub");
    expect(r.commandPath).toEqual(["t", "sub"]);
    expect(r.flags["m"]).toBe("foo");
  });

  it("traditional mode reads a dash-less first argument the same way", () => {
    const tar = load({
      parsing_mode: "traditional",
      flags: [flag("x", "boolean", { short: "x" }), flag("f", "string", { short: "f" })],
    });
    expect(parse(tar, "xfa.tar").flags["f"]).toBe("a.tar");
  });
});

/**
 * Before: `-cv` took "v" as the value of the optional enum `c` and refused it.
 * cli-builder-v1.1 §2.5: in a stack, a flag with default_when_present that is
 * not last takes its default, and the stack goes on.
 */
describe("an optional-enum flag inside a stack takes its default (#22609)", () => {
  const spec = load({
    flags: [
      flag("c", "enum", { short: "c", enum_values: ["on", "off"], default_when_present: "on" }),
      flag("v", "boolean", { short: "v" }),
      flag("m", "string", { short: "m" }),
      flag("w", "boolean", { short: "w" }),
    ],
  });

  for (const stack of ["-cv", "-wcv"]) {
    it(`${stack} sets both`, () => {
      const r = parse(spec, stack);
      expect(r.flags["c"]).toBe("on");
      expect(r.flags["v"]).toBe(true);
    });
  }

  it("a value-taking flag after it still takes the rest", () => {
    const r = parse(spec, "-cmfoo");
    expect(r.flags["c"]).toBe("on");
    expect(r.flags["m"]).toBe("foo");
  });

  it("last in a stack, it may take the next argument", () => {
    expect(parse(spec, "-vc", "off").flags["c"]).toBe("off");
  });

  it("it takes no attached value: the characters are more flags", () => {
    expect(problems(spec, "-coff")).toEqual(["unknown_flag"]);
    expect(parse(spec, "--c=off").flags["c"]).toBe("off");
  });
});

// ---------------------------------------------------------------------------
// 10. subcommand_first judges one argument (security review)
// ---------------------------------------------------------------------------

/**
 * Before: every positional typed while no command had been found raised its
 * own unknown_command, each searching for a suggestion and repeating what was
 * typed. Only the first non-flag argument can be the command.
 */
describe("subcommand_first reports only the first unknown command (#22609)", () => {
  const spec = load({
    parsing_mode: "subcommand_first",
    commands: [command("commit")],
  });

  const rejection = (...args: string[]) => {
    try {
      parse(spec, ...args);
    } catch (e) {
      return (e as ParseErrors).errors;
    }
    return [];
  };

  it("later arguments raise nothing and are not repeated", () => {
    const errors = rejection("comit", "hunter2", "--", "swordfish");
    expect(errors.map((e) => e.errorType)).toEqual(["unknown_command"]);
    expect(errors[0].message).toContain("comit");
  });

  // The contract's may_suggest: no search for a name over 64 bytes, plus 2.
  it("searches for a suggestion up to 66 characters and not beyond", () => {
    // Names stop at 64 bytes by default, so this spec raises that limit.
    const long = new SpecLoader("", { limits: { maxNameBytes: 66 } }).loadFromObject({
      cli_builder_spec_version: "1.0",
      name: "t",
      description: "d",
      parsing_mode: "subcommand_first",
      commands: [command("a".repeat(66))],
    });
    const suggestionFor = (typed: string) => {
      try {
        parse(long, typed);
      } catch (e) {
        return (e as ParseErrors).errors[0].suggestion;
      }
      return "parsed";
    };
    expect(suggestionFor("a".repeat(65))).toBe("a".repeat(66));
    expect(suggestionFor("a".repeat(67))).toBe(undefined);
  });
});

// ---------------------------------------------------------------------------
// 11. Built-in help in a stack (security review; contract README D16)
// ---------------------------------------------------------------------------

/**
 * Before: -h inside a stack showed no help, and `-vh sub` also reported
 * "-h/--help is not valid for command 'sub'".
 */
describe("a stacked -h is the same as a lone -h (#22609)", () => {
  const spec = load({
    version: "1",
    global_flags: [flag("v", "boolean", { short: "v" })],
    commands: [command("sub")],
  });

  const run = (...args: string[]) => new Parser(spec, ["t", ...args]).parse() as HelpResult;

  const cases: Array<[string[], string[]]> = [
    [["-vh"], ["t"]],
    [["-hv"], ["t"]],
    [["-vh", "sub"], ["t", "sub"]],
    [["-hv", "sub"], ["t", "sub"]],
  ];

  for (const [args, path] of cases) {
    it(`${args.join(" ")} shows help for ${path.join(" ")}`, () => {
      const result = run(...args);
      expect(result.commandPath).toEqual(path);
      expect(result.text).toEqual(run("-h", ...args.slice(1)).text);
    });
  }

  it("--version=x before a command is one problem, not two", () => {
    expect(problems(spec, "--version=x", "sub")).toEqual(["unexpected_value"]);
  });

  it("a spec's own -h is still its own, stacked or not", () => {
    const ls = load({
      flags: [
        flag("human", "boolean", { short: "h" }),
        flag("l", "boolean", { short: "l" }),
      ],
    });
    expect(parse(ls, "-lh").flags["human"]).toBe(true);
  });
});
