/**
 * shatter-coverage.ts -- does the kit actually vary anything? (VER37 5.7)
 * =======================================================================
 *
 * Conformance is not enough: a kit that varies NOTHING conforms perfectly,
 * and protects nobody. So the self-check also measures SHATTER COVERAGE:
 * across many schedules, every unspecified dimension must take at least two
 * observably different values. A dimension that never moves is reported as
 * `VER37_SHATTER_COVERAGE`.
 *
 *     dimension          observed through                      schedules
 *     -----------------  ------------------------------------  ---------------
 *     message            error.message                         "q7 Ü..", "ß→.."
 *     stack              error.stack                           ..
 *     extra string key   own string keys beyond code/codeName  "shattered_1f..", ..
 *     extra symbol key   own symbol keys' descriptions          ..
 *     toString           error.toString()                       ..
 *     toJSON             JSON.stringify(error)                  ..
 *     toPrimitive        String(error)                          ..
 *     inspect            error[Symbol.for("nodejs.util..")]()  ..
 *     meter              the calls a meter receives             [[3]], [[1],[2]], ..
 *     table meter        the same, for toAsciiTable             ..
 *
 * Each observation is made on a kit, through the kit's public face only.
 */

import type { Kit } from "../../src/kit.js";

/** The key Node's `util.inspect` uses; spelled here without importing it. */
const INSPECT = Symbol.for("nodejs.util.inspect.custom");

/** The fields every error of the package has; anything else is extra. */
const OWN_FIELDS = new Set(["code", "codeName", "name"]);

/** Runs `f`; returns what it threw. */
function thrownBy(f: () => unknown): Record<PropertyKey, unknown> {
  try {
    f();
  } catch (thrown) {
    return thrown as Record<PropertyKey, unknown>;
  }
  throw new Error("expected a refusal");
}

/** Text for anything, even a value whose own conversions misbehave. */
function show(f: () => unknown): string {
  try {
    return JSON.stringify(f()) ?? "undefined";
  } catch {
    return "threw";
  }
}

/** One schedule's value of every dimension. */
export function observe(kit: Kit): Record<string, string> {
  const g = kit.graph();
  const e = thrownBy(() => g.removeNode("missing"));
  const calls: number[] = [];
  const metered = kit.graph({ meter: (units: number) => { calls.push(units); } });
  metered.addEdge("a", "b");
  metered.addEdge("b", "c");
  metered.topologicalSort();
  metered.transitiveClosure("a");
  const tableCalls: number[] = [];
  kit.toAsciiTable(metered, { meter: (units: number) => { tableCalls.push(units); } });
  return {
    message: show(() => e.message),
    stack: show(() => e.stack),
    "extra string key": show(() => Object.keys(e).filter((k) => !OWN_FIELDS.has(k))),
    "extra symbol key": show(() => Object.getOwnPropertySymbols(e).filter((s) => s !== INSPECT && s !== Symbol.toPrimitive).map((s) => s.description)),
    toString: show(() => (e.toString as () => string)()),
    toJSON: show(() => JSON.stringify(e)),
    toPrimitive: show(() => String(e)),
    inspect: show(() => (typeof e[INSPECT] === "function" ? (e[INSPECT] as () => unknown)() : "absent")),
    meter: show(() => calls),
    "table meter": show(() => tableCalls),
  };
}

/**
 * The dimensions that took fewer than two distinct values across `kits`,
 * each as `VER37_SHATTER_COVERAGE: <dimension>`. Empty means every
 * dimension was shattered.
 */
export function shatterCoverageProblems(kits: readonly Kit[]): string[] {
  const seen = new Map<string, Set<string>>();
  for (const kit of kits) {
    for (const [dimension, value] of Object.entries(observe(kit))) {
      let values = seen.get(dimension);
      if (values === undefined) {
        values = new Set();
        seen.set(dimension, values);
      }
      values.add(value);
    }
  }
  return [...seen].filter(([, values]) => values.size < 2).map(([d]) => `VER37_SHATTER_COVERAGE: ${d}`);
}
