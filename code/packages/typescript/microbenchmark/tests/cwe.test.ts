/**
 * Hostile input and faulty hosts, by CWE class.
 *
 * Replayed reports are somebody else's JSON; the clock, the environment and the
 * output stream are injected, so each can be made to misbehave.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { analyze, collect, defaults, replayJson, type Config, type Pair } from "../src/index.js";
import { main, type DriverHost } from "../src/array-driver.js";

const quick = ["/x/array-driver.js", "--pairs", "1", "--target-ns", "1", "--max-batch", "1"];
const one: Config = { ...defaults(), pairs: 1, target_ns: 1n };

/** A well-behaved host recording into its own arrays; override any member. */
function host(change: Partial<DriverHost> = {}, environment: Record<string, string> = {}) {
  const out: string[] = [];
  const err: string[] = [];
  let tick = 0n;
  const fake: DriverHost = {
    clock: () => (tick += 1n),
    environment: (name) => environment[name],
    runtime: "v0",
    os: "test",
    arch: "test",
    out: (line) => void out.push(line),
    err: (line) => void err.push(line),
    ...change,
  };
  return { fake, out, err };
}

const fail = (message: string) => () => {
  throw new Error(message);
};

describe("the command with an injected host", () => {
  it("reports the revision it was given or found", () => {
    for (const [args, environment, expected] of [
      [["--revision", "given"], { GIT_REVISION: "primary" }, "given"],
      [[], { GIT_REVISION: "primary", GITHUB_SHA: "second" }, "primary"],
      [[], { GIT_REVISION: "", GITHUB_SHA: "second" }, "second"],
      [[], {}, "unknown"],
    ] as const) {
      const { fake, out, err } = host({}, environment);
      expect(main([...quick, ...args], fake)).toBe(0);
      expect(replayJson(out[0]!).pairs).toHaveLength(1);
      expect((JSON.parse(out[0]!) as { revision: string }).revision).toBe(expected);
      expect(err).toEqual([]);
    }
  });

  for (const [fault, change, message] of [
    ["a clock that throws", { clock: fail("no clock") }, "no clock"],
    ["a clock that stands still", { clock: () => 0n }, "calibration limit exhausted"],
    ["a clock that returns text", { clock: () => "later" as never }, "clock must be"],
    ["a clock past 64 bits", { clock: () => 1n << 70n }, "clock must fit"],
    ["an unreadable environment", { environment: fail("EPERM") }, "EPERM"],
    ["an oversized platform name", { os: "" }, "os metadata"],
    ["a closed standard output", { out: fail("EPIPE") }, "EPIPE"],
  ] as const) {
    it(`CWE-703: exits 1 with no report on ${fault}`, () => {
      const { fake, out, err } = host(change as Partial<DriverHost>);
      expect(main(quick, fake)).toBe(1);
      expect(out).toEqual([]);
      expect(err).toHaveLength(1);
      expect(err[0]).toContain(message);
    });
  }

  it("CWE-703: does not claim success when standard error is broken too", () => {
    const { fake } = host({ err: fail("EPIPE") });
    expect(() => main(["/x/array-driver.js", "--mystery"], fake)).toThrow("EPIPE");
  });
});

describe("faulty workloads", () => {
  const clock = () => {
    let tick = 0n;
    return () => (tick += 1n);
  };

  it("CWE-703: returns no partial report when a workload fails part way", () => {
    let calls = 0;
    const flaky = (n: bigint) => {
      if (++calls > 2) throw new Error("workload crashed");
      return n;
    };
    expect(() => collect(flaky, (n) => n, 1n, one, clock())).toThrow("workload crashed");
  });

  it("CWE-20: refuses a workload that returns something other than an integer", () => {
    for (const bad of ["1", 1.5, NaN, undefined]) {
      expect(() => collect(() => bad as never, (n) => n, 1n, one, clock())).toThrow("checksum");
    }
  });

  it("CWE-190: refuses checksum arithmetic that would pass 64 bits", () => {
    const big = (n: bigint) => n * (1n << 62n);
    expect(() => collect(big, big, 1n << 62n, { ...one, target_ns: 1n << 62n }, clock())).toThrow(
      "batch checksum arithmetic",
    );
  });
});

describe("hostile replay input", () => {
  it("CWE-770: refuses more than 10,000 pairs", () => {
    const pair: Pair = { baseline_ns: 1, candidate_ns: 1, order: "baseline-first" };
    expect(() => analyze(Array(10_001).fill(pair))).toThrow("at most 10000");
  });

  it("CWE-674: fails with an ordinary error on 100,000 levels of nesting", () => {
    for (const [open, close] of [["[", "]"], ['{"a":', "}"]]) {
      expect(() => replayJson(`${open!.repeat(100_000)}1${close!.repeat(100_000)}`)).toThrow();
    }
  });

  it("CWE-20: rejects duplicate members, including escaped spellings", () => {
    expect(() => replayJson('{"config":1,"c\\u006fnfig":2}')).toThrow("duplicate JSON object member");
    expect(() => replayJson('{"config":')).toThrow(SyntaxError);
  });

  it("CWE-1321: refuses a __proto__ member without touching any prototype", () => {
    expect(() => replayJson('{"__proto__":{"polluted":1}}')).toThrow("unknown report member: __proto__");
    expect(({} as Record<string, unknown>)["polluted"]).toBe(undefined);
  });

  it("CWE-502: does not believe a report's own analysis", () => {
    const { fake, out } = host();
    main(quick, fake);
    const forged = out[0]!.replace(/"ratio":[0-9.]+/, '"ratio":0.001');
    expect(() => replayJson(forged)).toThrow("does not match");
  });
});
