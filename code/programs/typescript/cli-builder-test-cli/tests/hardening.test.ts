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
