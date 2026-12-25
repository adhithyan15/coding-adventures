/**
 * The error paths and boundary cases of the library, one module at a time.
 *
 * The judge that runs other packages' tests is made of these files, so each of
 * their refusals is exercised here, not only their success paths.
 */
import { describe, it } from "node:test";
import { expect, AssertionError } from "../dist/matchers.js";
import { Parser, ParseErrors, HelpGenerator, type CliSpec } from "../dist/cli_builder.js";
import { checkRecord, buildSelfCorpusSuite } from "../dist/corpus.js";
import { Ctx, Suite } from "../dist/harness.js";
import { pass } from "../dist/verdict.js";
import { parseFile, TfvError } from "../dist/tfv.js";
import { SplitMix64, shuffleOrder } from "../dist/prng.js";
import { equalsDeep, formatValue } from "../dist/equality.js";
import * as pbt from "../dist/pbt.js";
import * as fuzz from "../dist/fuzz.js";
import * as warrant from "../dist/warrant.js";
import * as sat from "../dist/sat.js";
import { guardDescribeBody, guardHookBody, guardTestBody } from "../dist/sabotage.js";
import type { Record as TfvRecord, Value } from "../dist/types.js";

const text = (value: string): Value => ({ kind: "text", value });
const int = (n: number | bigint): Value => ({ kind: "int", text: String(n) });
const list = (...items: Value[]): Value => ({ kind: "list", items });
const record = (fields: { [name: string]: Value }): TfvRecord => ({ id: "r", fields: new Map(Object.entries(fields)) });
const check = (fields: { [name: string]: Value }) => checkRecord(new Ctx(0n, false), record(fields));

describe("sabotage guards outside a sabotaged run", () => {
  it("refuse to wrap anything", () => {
    for (const guard of [guardTestBody, guardHookBody, guardDescribeBody]) {
      expect(() => guard(() => {})).toThrow("need never-pass");
    }
  });
});

const spec: CliSpec = {
  specVersion: "1.0",
  name: "tool",
  description: "A tool",
  version: "1.2.3",
  parsingMode: "gnu",
  builtinFlags: { help: true, version: true },
  globalFlags: [{ id: "g", long: "gg", description: "global", type: "count" }],
  flags: [
    { id: "num", short: "n", long: "num", description: "number", type: "integer" },
    { id: "mode", short: "m", long: "mode", description: "mode", type: "enum", enumValues: ["a", "b"], default: "a" },
    { id: "force", short: "f", description: "force", type: "boolean" },
    { id: "rec", short: "r", description: "recurse", type: "boolean" },
    { id: "out", short: "o", description: "out", type: "string", valueName: "FILE" },
  ],
  arguments: [
    { id: "src", display_name: "source", description: "source", type: "string", required: true },
    { id: "dst", description: "destination", type: "string" },
    { id: "rest", description: "rest", type: "string", variadic: true },
  ],
};

const errorsOf = (argv: string[], s: CliSpec = spec): string[] => {
  try {
    new Parser(s, ["tool", ...argv]).parse();
  } catch (error) {
    if (error instanceof ParseErrors) return error.errors.map((e) => e.code);
    throw error;
  }
  return [];
};

describe("harness edges", () => {
  // A test that throws becomes `panic`.  What was thrown goes to the host's
  // report only, never into the TAP (VER00 §7.3), and it may be any value:
  //
  //   thrown                  reported text
  //   an Error with a stack   the stack
  //   an Error without one    its message
  //   anything else           String(value)
  const stackless = new Error("secret-message");
  delete stackless.stack;
  const thrown: [string, unknown, (line: string) => boolean][] = [
    ["an error with a stack", new Error("secret-stack"), (line) => line.startsWith("Error: secret-stack\n")],
    ["an error without a stack", stackless, (line) => line === "secret-message"],
    ["a thrown string", "secret-string", (line) => line === "secret-string"],
  ];
  for (const [name, value, reported] of thrown) {
    it(`reports ${name} to the host and keeps it out of the TAP`, async () => {
      const problems: string[] = [];
      const suite = new Suite();
      suite.add("boom", () => {
        throw value;
      });
      const summary = await suite.run({ report: { info: () => {}, problem: (line) => problems.push(line) } });

      expect(problems).toHaveLength(1);
      expect(reported(problems[0])).toBe(true);
      expect(summary.failed).toBe(1);
      expect(summary.exitCode).toBe(1);
      expect(summary.tapOutput.join("\n")).toContain('failure_id: "panic"');
      expect(summary.tapOutput.join("\n")).not.toContain("secret");
    });
  }

  it("bails on an empty test id before running anything", async () => {
    let ran = 0;
    const suite = new Suite();
    suite.add("fine", () => {
      ran++;
      return pass();
    });
    suite.add("", () => pass());
    const summary = await suite.run();

    expect(ran).toBe(0);
    expect(summary.bailed).toBe(true);
    expect(summary.exitCode).toBe(1);
    expect(summary.tapOutput[summary.tapOutput.length - 1]).toBe("Bail out! invalid test id ");
  });
});

describe("cli_builder edges", () => {
  it("renders usage, arguments and options, required or not, variadic or not", () => {
    const help = new HelpGenerator(spec).generate();
    expect(help).toContain("tool [OPTIONS] <SOURCE> [DST] [REST...]");
    expect(help).toContain("<SOURCE>");
    expect(help).toContain("source. Required.");
    expect(help).toContain("rest. Optional. Repeatable.");
    expect(help).toContain("-o <FILE>");
    expect(help).toContain("[default: a]");
    const bare: CliSpec = {
      specVersion: "1.0",
      name: "bare",
      description: "d",
      parsingMode: "gnu",
      builtinFlags: { help: false, version: false },
      globalFlags: [],
      flags: [],
      arguments: [{ id: "all", description: "all", type: "string", required: true, variadic: true }],
    };
    expect(new HelpGenerator(bare).generate()).toBe(
      "USAGE\n  bare <ALL...>\n\nDESCRIPTION\n  d\n\nARGUMENTS\n  <ALL...>          all. Required. Repeatable.",
    );
  });

  it("strips the program name, or node and the script, or nothing from empty argv", () => {
    const argvs = [["tool", "x"], ["/bin/tool", "x"], ["c:\\tool", "x"], ["node", "cli.mjs", "x"]];
    for (const argv of argvs) {
      const result = new Parser(spec, argv).parse() as { arguments: Record<string, unknown> };
      expect(result.arguments).toEqual({ src: "x", dst: null, rest: [] });
    }
    expect(() => new Parser(spec, []).parse()).toThrow("Required argument 'src'");
    expect(new Parser(spec, ["tool", "-h"]).parse()).toHaveProperty("text");
    expect(new Parser(spec, ["tool", "--version"]).parse()).toEqual({ version: "1.2.3" });
  });

  it("accepts short flags with and without =, stacks, and variadic arguments", () => {
    const result = new Parser(spec, ["tool", "-n", "3", "-m=b", "-o", "f", "-fr", "s", "d", "a", "b", "--", "-x"]).parse() as {
      flags: Record<string, unknown>;
      arguments: Record<string, unknown>;
    };
    expect(result.flags).toEqual({ num: 3, mode: "b", out: "f", force: true, rec: true, g: null });
    expect(result.arguments).toEqual({ src: "s", dst: "d", rest: ["a", "b", "-x"] });
    const single = new Parser(spec, ["tool", "-f", "--num=-4", "-fo", "s"]).parse() as { flags: Record<string, unknown> };
    expect(single.flags.force).toBe(true);
    expect(single.flags.num).toBe(-4);
  });

  it("reports every error at once", () => {
    expect(errorsOf(["-z", "-fz", "-n", "-f", "s"])).toEqual(["UNKNOWN_FLAG", "UNKNOWN_FLAG", "MISSING_FLAG_VALUE"]);
    expect(errorsOf(["--num"])).toEqual(["MISSING_FLAG_VALUE", "MISSING_REQUIRED_ARGUMENT"]);
    expect(errorsOf(["-o"])).toEqual(["MISSING_FLAG_VALUE", "MISSING_REQUIRED_ARGUMENT"]);
    expect(errorsOf(["--num=x", "--mode=z", "--nope=1", "s"])).toEqual([
      "INVALID_INTEGER_VALUE",
      "INVALID_ENUM_VALUE",
      "UNKNOWN_FLAG",
    ]);
    expect(() => new Parser(spec, ["tool", "--a", "--b"]).parse()).toThrow("3 parse errors");
    const needs: CliSpec = { ...spec, flags: [{ id: "k", description: "k", type: "string", required: true }] };
    expect(errorsOf(["s"], needs)).toEqual(["MISSING_REQUIRED_FLAG"]);
  });
});

describe("corpus edges", () => {
  it("refuses records whose fields are missing or of the wrong kind", () => {
    expect(() => check({})).toThrow('missing field "op"');
    expect(() => check({ op: int(1) })).toThrow("expected text");
    expect(() => check({ op: text("splitmix64"), seed: text("1") })).toThrow("expected int");
    expect(() => check({ op: text("splitmix64"), seed: int(1), outputs: int(1) })).toThrow("expected list");
    expect(() => check({ op: text("splitmix64"), seed: int(1), outputs: list(text("1")) })).toThrow("int item");
    expect(() => check({ op: text("shuffle"), seed: int(1), ids: list(int(1)) })).toThrow("text item");
    expect(() => check({ op: text("error_is"), raised: int(1) })).toThrow("null or text");
    expect(() => check({ op: text("failure_id_valid"), input: text("x"), valid: int(1) })).toThrow("valid must be bool");
    expect(() => check({ op: text("fnv1a64"), input: int(1) })).toThrow("input must be bytes");
    expect(() => check({ op: text("nope") })).toThrow('unknown op "nope"');
  });

  it("reports a disagreement with the verdict it got", () => {
    const same = { op: text("deep_equal"), actual: int(1), expected: int(1) };
    expect(check({ ...same, verdict: text("pass") }).status).toBe("pass");
    const wrong = check({ ...same, verdict: text("fail"), failure_id: text("not-deep-equal") }) as { message: string };
    expect(wrong.message).toContain("the core said pass");
    const failed = check({ ...same, expected: int(2), verdict: text("pass") }) as { message: string };
    expect(failed.message).toContain("the core said fail (not-deep-equal");
    expect(check({ op: text("error_is"), raised: { kind: "null" }, expected: text("a"), verdict: text("pass") }).status).toBe("fail");
  });

  it("requires a rejected TFV text to be rejected, and records a malformed record", async () => {
    expect(check({ op: text("tfv_reject"), text: text("tfv 1\n") }).status).toBe("fail");
    expect(check({ op: text("tfv_reject"), text: text("nope") }).status).toBe("pass");
    // A parser failure that is not a TfvError is not a rejection.
    const odd = check({ op: text("tfv_reject"), text: { kind: "text", value: null as unknown as string } });
    expect(odd.status).toBe("fail");
    const summary = await buildSelfCorpusSuite([record({})]).run({ silent: true });
    expect(summary.failed).toBe(1);
    expect(summary.tapOutput.join("\n")).toContain("corpus-malformed");
  });
});

describe("tfv and prng edges", () => {
  it("rejects each malformed token and record", () => {
    const bad = [
      "r R1", "r R1 Ka", "r R01", "r R1 Ka I-0", "r R1 Ka Nx", "r R1 Ka Tx", "r R1 Ka Fx", "r R1 Ka D00",
      "r R1 Ka Xa", "r R1 Ka Sa", "r R1 Ka Sff", "r R1 Ka L01", "r R1 Ka M01", "r R1 Ka Q", "r X1", "r R1 bad N",
      "r R9007199254740993", "!! R0", "r R0 ", "r R0\r", "r R0 extra", "r R2 Ka N Ka N", "r R1 Ka M2 N N N N",
      `r R1 Ka ${"L1 ".repeat(65)}N`, `r R1 Ka ${"M1 N ".repeat(65)}N`,
    ];
    for (const line of bad) expect(() => parseFile(`tfv 1\n${line}\n`)).toThrow(TfvError);
    expect(() => parseFile("tfv 1\nr R0\nr R0\n")).toThrow("duplicate record id");
    expect(parseFile("tfv 1\n# note\n\nr R0").length).toBe(1);
  });

  it("orders an id before the longer ids that start with it", () => {
    expect(shuffleOrder(3n, ["ab", "a", "abc"])).toEqual(shuffleOrder(3n, ["a", "ab", "abc"]));
  });

  it("bounds its argument", () => {
    const rng = new SplitMix64(1n);
    expect(() => rng.bounded(0)).toThrow("1 <= n");
    expect(() => rng.bounded(0x1_0000_0001n)).toThrow("1 <= n");
  });
});

describe("bounded rejection sampling", () => {
  it("draws again below the threshold", () => {
    // A real draw lands below the threshold about once in 2^32 tries, so the
    // source of draws is replaced: first one that must be rejected, then 5.
    class Scripted extends SplitMix64 {
      draws = [0n, 5n];
      override nextU64(): bigint {
        return this.draws.shift()!;
      }
    }
    const rng = new Scripted(0n);
    expect(rng.bounded(3)).toBe(2);
    expect(rng.draws).toEqual([]);
  });
});

describe("equality edges", () => {
  it("expect.any knows each primitive wrapper", () => {
    const pairs: [unknown, unknown][] = [
      [Boolean, true], [BigInt, 1n], [Symbol, Symbol()], [Function, () => 1], [Object, {}],
      [String, new String("a")], [Number, new Number(1)], [Boolean, new Boolean(false)],
    ];
    for (const [ctor, value] of pairs) expect(value).toEqual(expect.any(ctor));
    expect(1).not.toEqual(expect.any("not a constructor"));
  });

  it("matchers work on either side, in maps, and in cycles", () => {
    expect(equalsDeep(expect.any(Number), 1, false)).toBe(true);
    expect({ a: expect.anything() }).toEqual({ a: 1 });
    expect(new Map([["k", 1]])).toEqual(new Map([["k", expect.any(Number)]]));
    expect(new Map([["k", 1]])).not.toEqual(new Map([["j", expect.any(Number)]]));
    expect(new Map([["k", 1]])).not.toEqual(new Map([["k", expect.any(String)]]));
    expect(new Map()).not.toEqual(new Map([["k", expect.anything()]]));
    const ring: { self?: unknown; n: number } = { n: 1 };
    ring.self = ring;
    expect(equalsDeep(ring, ring, true)).toBe(true);
    expect([1, 2]).not.toMatchObject([1]);
    expect({ a: 1 }).not.toEqual({ a: expect.any(Number), b: 2 });
    expect([1]).not.toEqual({ a: expect.anything() });
  });

  it("never throws while describing a value", () => {
    const hostile = { toJSON: () => { throw new Error("no"); }, toString: () => { throw new Error("no"); } };
    expect(formatValue(hostile)).toBe("[unprintable]");
    expect(formatValue(Object.assign(Object.create(null), { toJSON: () => undefined }))).toBe("[unprintable]");
    expect(formatValue(undefined)).toBe("undefined");
  });
});

describe("matcher edges", () => {
  it("describes anonymous and non-Error cases", () => {
    const anonymous = { [Symbol.hasInstance]: () => false } as unknown as ErrorConstructor;
    expect(() => expect(1).toBeInstanceOf(anonymous)).toThrow("instance of Function");
    expect(() => expect(1).toThrow()).toThrow("requires a function");
    expect(() => {
      throw "a string";
    }).toThrow("a string");
    expect({ a: 1 }).not.toHaveProperty("a.b.c");
    expect({ "a[": 1 }).toHaveProperty("a[", 1);
    expect({}).not.toHaveProperty("x]y");
    expect(() => expect.fail()).toThrow(AssertionError);
    expect((expect(Promise.resolve()).resolves as unknown as Record<string, unknown>).nope).toBeUndefined();
  });
});

describe("pbt edges", () => {
  const seeded = () => new SplitMix64(7n);

  it("names its failure ids and draws wide integers", () => {
    for (const id of [pbt.FID_COUNTEREXAMPLE, pbt.FID_EXHAUSTED, pbt.FID_TIMEOUT, pbt.FID_PANIC]) {
      expect(pbt.isPbtFailureId(id)).toBe(true);
    }
    expect(pbt.isPbtFailureId("other")).toBe(false);
    const rng = seeded();
    for (const n of [5n, 1n << 40n, (1n << 63n) + 1n]) expect(pbt.boundedU64(rng, n)).toBeLessThan(n);
    for (const max of [1n << 40n, (1n << 64n) - 1n, 1n << 100n]) {
      expect(pbt.genBoundedInt(rng, 0n, max)).toBeLessThanOrEqual(max);
    }
    expect(() => pbt.genBoundedInt(rng, 1n, 0n)).toThrow("minVal");
  });

  it("shrinks toward a reachable target, and gives up where nothing smaller fails", () => {
    expect(pbt.shrinkInt(100n, 0n, -200n, 200n, (x) => x < 50n)[0]).toBe(50n);
    expect(pbt.shrinkInt(-100n, 0n, -200n, 200n, (x) => x > -51n)[0]).toBe(-51n);
    expect(pbt.shrinkInt(7n, 0n, 0n, 10n, (x) => x !== 7n)).toEqual([7n, 0]);
    expect(pbt.shrinkInt(5n, 0n, 1n, 10n, (x) => x < 1n)).toEqual([1n, 3]);
    expect(pbt.shrinkList([1n, 2n], 0n, () => false)).toEqual([[], 1]);
    // Only a list holding both 3 and 4 fails: neither half does.
    const both = (l: bigint[]) => !(l.includes(3n) && l.includes(4n));
    expect(pbt.shrinkList([3n, 1n, 2n, 4n], 0n, both)[0]).toEqual([3n, 4n]);
    // The right half alone fails.
    expect(pbt.shrinkList([0n, 0n, 0n, 9n], 0n, (l) => !l.some((x) => x > 5n))[0]).toEqual([6n]);
  });

  it("builds generators and refuses impossible ones", () => {
    expect(() => pbt.Gen.list(2, 1, pbt.Gen.bool())).toThrow("minLen");
    expect(() => pbt.Gen.oneOf()).toThrow("at least one");
    expect(() => pbt.genPrimitive(1, "f32", 1)).toThrow("unknown primitive");
    expect(() => pbt.genBytes(1, 2, 1, 1)).toThrow("invalid byte lengths");
  });

  it("hides thrown text unless asked to reveal it", () => {
    const boom = () => {
      throw new Error("secret");
    };
    const strange = () => {
      throw "plain";
    };
    const run = (reveal: boolean, gen: (r: SplitMix64) => number, prop: (n: number) => boolean) =>
      pbt.checkProperty(1, { revealCounterexamples: reveal }, gen, prop) as { failureId: string; message: string };
    expect(run(false, boom, () => true).message).not.toContain("secret");
    expect(run(true, boom, () => true).message).toContain("secret");
    expect(run(true, strange, () => true).message).toContain("plain");
    expect(run(false, () => 1, boom).failureId).toBe(pbt.FID_PANIC);
    const cycle: unknown[] = [];
    cycle.push(cycle);
    const verdict = pbt.checkProperty(1, {}, () => cycle, () => false, () => {
      throw new Error("shrink broke");
    });
    expect(verdict.status).toBe("fail");
  });
});

describe("fuzz edges", () => {
  const pass = (): fuzz.FuzzOutcome => ({ status: "pass" });

  it("refuses unusable options before calling the target", () => {
    const corpus = [new Uint8Array([1])];
    const bad: [unknown, unknown, string][] = [
      [corpus, { seed: 1.5 }, "safe integer"],
      [corpus, { seed: "1" }, "bigint or safe integer"],
      [corpus, { maxIterations: -1 }, "maxIterations"],
      ["no", {}, "must be an array"],
      [new Array(4097).fill(corpus[0]), {}, "4096 entries"],
      [[1], {}, "Uint8Array values"],
      [[new Uint8Array(1_048_577)], {}, "entry exceeds"],
      [new Array(17).fill(new Uint8Array(1_048_576)), {}, "exceeds 16777216 bytes"],
    ];
    for (const [initial, opts, message] of bad) {
      expect(() => fuzz.fuzzTarget(initial as Uint8Array[], opts as fuzz.FuzzOptions, pass)).toThrow(message);
    }
    // A length that lies: only a proxy of a real array can do it.
    const lying = new Proxy(corpus, { get: (t, k) => (k === "length" ? -1 : Reflect.get(t, k)) });
    expect(() => fuzz.fuzzTarget(lying, {}, pass)).toThrow("safe array length");
  });

  it("refuses an unknown outcome and counts timeouts and oom", () => {
    const corpus = [new Uint8Array([1])];
    expect(() => fuzz.fuzzTarget(corpus, { maxIterations: 1 }, () => ({ status: "odd" }) as never)).toThrow("unknown fuzz outcome");
    for (const status of ["timeout", "oom"] as const) {
      const report = fuzz.fuzzTarget(corpus, { maxIterations: 3 }, () => ({ status }));
      expect(report.triage[status]).toBe(1);
      expect(report.clean).toBe(false);
    }
  });

  it("minimises only while the signature holds", () => {
    const sig = fuzz.crashSignature("k", ["f"]);
    const crashOn = (input: Uint8Array): fuzz.FuzzOutcome =>
      input.includes(9) ? { status: "crash", kind: "k", frames: ["f"] } : { status: "crash", kind: "other", frames: [] };
    expect(Array.from(fuzz.minimizeCrashingInput(new Uint8Array([0, 5, 9, 5]), sig, crashOn))).toEqual([9]);
    expect(fuzz.minimizeCrashingInput(new Uint8Array(0), sig, crashOn).length).toBe(0);
    const needsLength = (input: Uint8Array): fuzz.FuzzOutcome =>
      input.length === 3 ? { status: "crash", kind: "k", frames: ["f"] } : { status: "pass" };
    expect(Array.from(fuzz.minimizeCrashingInput(new Uint8Array([0, 0, 7]), sig, needsLength))).toEqual([0, 0, 0]);
  });

  it("leaves crashes with unusable details unrecorded", () => {
    const details: unknown[] = [
      { kind: 1, frames: [] },
      { kind: "k", frames: "no" },
      { kind: "k".repeat(300), frames: [] },
      { kind: "k", frames: new Array(65).fill("f") },
      { kind: "k", frames: [1] },
      { kind: "k", frames: ["f".repeat(300)] },
    ];
    for (const detail of details) {
      const report = fuzz.fuzzTarget([new Uint8Array([1])], { maxIterations: 1 }, () => ({ status: "crash", ...(detail as object) }) as never);
      expect(report.crashes).toEqual([]);
      expect(report.unrecordedCrashOutcomes).toBeGreaterThan(0);
    }
  });

  it("mutators leave short or empty data alone and default on odd widths", () => {
    const data = new Uint8Array([1, 2]);
    for (const out of [fuzz.byteArithmetic(data, 0, 1, 4), fuzz.boundaryInsert(data, 0, 4, 1), fuzz.byteArithmetic(data, 0, 1, 0),
      fuzz.boundaryInsert(data, 0, 0, 1), fuzz.blockDelete(data, 0, 0), fuzz.blockDuplicate(data, 0, 0, 0)]) {
      expect(Array.from(out)).toEqual([1, 2]);
    }
  });
});

describe("warrant edges", () => {
  const module = (body: string): string => `warrant m\n${body}\n`;
  const ctx = (): warrant.EvaluatorContext => ({
    models: new Map(),
    hostOps: {},
    env: new Map(),
    depth: 0,
    budget: { count: 0, limit: 100 },
  });
  const evaluate = (source: string): unknown =>
    warrant.evaluateWarrantExpr(new warrant.WarrantParser(warrant.tokenizeWarrant(source)).parseExpr(), ctx());

  it("rejects malformed source with a positioned error", () => {
    const bad = ["b\"", "b\"abc\"", "b\"zz\"", "01", "?", "  a\n    b\n c"];
    for (const source of bad) expect(() => warrant.tokenizeWarrant(source)).toThrow("W0001");
    for (const source of ["", "warrant", "nope m\n", module("junk"), "warrant m profile p\n", module("op f(a: Bytes<>) -> Bool")]) {
      expect(() => warrant.parseWarrant(source)).toThrow("W0001");
    }
    for (const source of ["match 1 with Nope -> 1", "1 < 2 < 3", ")", "("]) expect(() => evaluate(source)).toThrow("W0001");
  });

  it("evaluates every expression form", () => {
    expect(evaluate("[1, 2]")).toEqual([1n, 2n]);
    expect(evaluate("[]")).toEqual([]);
    expect(evaluate("false => true")).toBe(true);
    expect(evaluate("true or false and not false")).toBe(true);
    expect(evaluate("- 2 * 3 + 1 - 1")).toBe(-6n);
    expect(evaluate('len(b"00ff")')).toBe(2n);
    expect(evaluate("if false then 1 else 2")).toBe(2n);
    expect(evaluate("match None with None -> 1 | Some(v) -> v")).toBe(1n);
    expect(evaluate("match Some(3) with None -> 1 | Some(v) -> v")).toBe(3n);
    expect(evaluate("match Ok(4) with Err(e) -> e | Ok(v) -> v")).toBe(4n);
    expect(evaluate("match Err(E.Bad) with Ok(v) -> v | Err(e) -> e")).toBe("E.Bad");
    expect(() => evaluate("match 1 with None -> 1")).toThrow();
    for (const source of ["missing", "len(1)", "nope(1)", "1 + true"]) expect(() => evaluate(source)).toThrow();
    const deep = { ...ctx(), depth: 65 };
    expect(() => warrant.evaluateWarrantExpr({ kind: "bool", value: true }, deep)).toThrow("depth");
    const spent = { ...ctx(), budget: { count: 100, limit: 100 } };
    expect(() => warrant.evaluateWarrantExpr({ kind: "bool", value: true }, spent)).toThrow("step limit");
  });

  it("compares values of each shape", () => {
    const eq = warrant.areWarrantValuesEqual;
    expect(eq({ err: "a" }, { err: "a" })).toBe(true);
    expect(eq({ some: 1n }, { some: 1n })).toBe(true);
    expect(eq({ ok: 1n }, { ok: 2n })).toBe(false);
    expect(eq(new Uint8Array([1]), new Uint8Array([2]))).toBe(false);
    expect(eq(new Uint8Array([1]), new Uint8Array(2))).toBe(false);
    expect(eq([1n], [2n])).toBe(false);
    expect(eq([1n], [])).toBe(false);
    expect(eq({ a: 1 }, { b: 1 })).toBe(false);
  });
});

describe("sat edges", () => {
  /** Pigeonhole: `n` pigeons in `n - 1` holes, unsatisfiable and conflict-heavy. */
  const pigeonhole = (n: number): sat.Solver => {
    const solver = new sat.Solver();
    const holes = n - 1;
    const at = (p: number, h: number, negative: boolean) => sat.makeLit(p * holes + h, negative);
    for (let i = 0; i < n * holes; i++) solver.newVar();
    for (let p = 0; p < n; p++) solver.addClause(Array.from({ length: holes }, (_, h) => at(p, h, false)));
    for (let h = 0; h < holes; h++) {
      for (let p = 0; p < n; p++) {
        for (let q = p + 1; q < n; q++) solver.addClause([at(p, h, true), at(q, h, true)]);
      }
    }
    return solver;
  };

  it("restarts, and rescales activities before they overflow", () => {
    const solver = pigeonhole(7);
    const inner = solver as unknown as { varInc: number; clauseInc: number };
    inner.varInc = 9.9e99;
    inner.clauseInc = 1e101;
    expect(solver.solve()).toBe("unsat");
    expect(solver.restarts).toBeGreaterThan(0);
    expect(inner.clauseInc).toBeLessThan(1e100);
    expect(inner.varInc).toBeLessThan(1e100);
    const bumped = pigeonhole(5);
    (bumped as unknown as { varInc: number }).varInc = 2e100;
    expect(bumped.solve()).toBe("unsat");
  });

  it("respects budgets", () => {
    expect(pigeonhole(6).solve({ maxConflicts: 1 })).toBe("unknown");
    expect(pigeonhole(6).solve({ maxSteps: 1 })).toBe("unknown");
  });

  it("grows for assumption variables and fails closed on contradictions", () => {
    const solver = new sat.Solver();
    expect(solver.solveWithAssumptions([sat.makeLit(3, false), sat.makeLit(3, false)])).toBe("sat");
    expect(solver.nVars()).toBe(4);
    const chain = new sat.Solver();
    for (let i = 0; i < 3; i++) chain.newVar();
    chain.addClause([sat.makeLit(0, true), sat.makeLit(1, false)]);
    chain.addClause([sat.makeLit(0, true), sat.makeLit(1, true)]);
    expect(chain.solveWithAssumptions([sat.makeLit(2, false), sat.makeLit(0, false)])).toBe("unsat");
    expect(chain.solveWithAssumptions([sat.makeLit(0, false), sat.makeLit(0, true)])).toBe("unsat");
    expect(chain.value(sat.makeLit(0, false))).toBe(sat.LBool.Undef);
  });
});
