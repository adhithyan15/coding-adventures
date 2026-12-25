/**
 * @coding-adventures/cli-builder
 *
 * A declarative CLI argument parsing library driven by directed graphs
 * and state machines. Write a JSON spec file; get a fully parsed,
 * validated, and typed result back.
 *
 * === Quick Start ===
 *
 * ```typescript
 * import { Parser } from "@coding-adventures/cli-builder";
 *
 * // Using a spec file:
 * const parser = new Parser("./my-tool-spec.json", process.argv);
 * const result = parser.parse();
 *
 * if ("text" in result) {
 *   // HelpResult
 *   process.stdout.write(result.text + "\n");
 *   process.exit(0);
 * } else if ("version" in result && !("flags" in result)) {
 *   // VersionResult
 *   process.stdout.write(result.version + "\n");
 *   process.exit(0);
 * } else {
 *   // ParseResult
 *   console.log(result.flags, result.arguments);
 * }
 * ```
 *
 * === Architecture ===
 *
 * The library is built from five components:
 *
 * The core takes the spec as text and judges paths through an injected
 * `pathKind`; only the `*.host.ts` files touch the operating system. The
 * `Parser` exported here reads a spec file and looks at paths for you.
 *
 * 1. **SpecLoader** — validates the JSON spec, building
 *    the internal `CliSpec` type. Uses `DirectedGraph.hasCycle()` to
 *    detect circular `requires` dependencies.
 *
 * 2. **TokenClassifier** — classifies each argv token into a typed event
 *    (LONG_FLAG, SHORT_FLAG, STACKED_FLAGS, POSITIONAL, etc.) using
 *    longest-match-first disambiguation.
 *
 * 3. **Parser** — drives the three-phase algorithm: routing (directed
 *    graph traversal), scanning (modal state machine), and validation.
 *
 * 4. **PositionalResolver** — assigns positional tokens to named argument
 *    slots using the "last-wins" partitioning algorithm.
 *
 * 5. **FlagValidator** — checks flag constraints: conflicts_with, requires
 *    (transitive via G_flag), required flags, and exclusive groups.
 *
 * @module cli-builder
 */

// Everything pure, then the Node conveniences. An explicit export wins over
// `export *`, so `Parser`, `SpecLoader`, `PositionalResolver` and
// `coerceValue` here are the path-aware ones from api.host.ts, as they have
// always behaved; the pure classes are also here as `CoreParser` and
// `CoreSpecLoader`.
export * from "./core.js";
export {
  Parser,
  SpecLoader,
  PositionalResolver,
  coerceValue,
  validateSpec,
} from "./api.host.js";
export { nodePathKind, readSpecFile } from "./node.host.js";
