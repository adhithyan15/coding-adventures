/**
 * core.ts — CLI Builder without any access to the host.
 *
 * Everything exported here is pure computation: specs come in as text (or
 * objects), arguments as a list, and paths are judged only by an injected
 * `pathKind`. Import this when the composer supplies those itself; import the
 * package root (`index.ts`) for the Node conveniences as well.
 *
 * `CoreParser` and `CoreSpecLoader` are the same classes under the names the
 * package root can export them by, since its `Parser` and `SpecLoader` are the
 * path-taking ones.
 *
 * @module core
 */

// The type exports come first: they vanish when the types are stripped, and
// Node's coverage report counts stripped lines at the end of a file as missed.
export type { ValidationResult } from "./validate.js";
export type { ParseError } from "./errors.js";
export type { ParserOptions } from "./parser.js";
export type { Limits } from "./limits.js";
export type { SpecLimitCode } from "./errors.js";
// Every type these two modules declare is public. `export type *` says so in
// one line each, so a new type cannot be forgotten here.
export type * from "./types.js";
export type * from "./token-classifier.js";

export { Parser, Parser as CoreParser } from "./parser.js";
export { SpecLoader, SpecLoader as CoreSpecLoader } from "./spec-loader.js";
export { TokenClassifier } from "./token-classifier.js";
export { PositionalResolver, coerceValue } from "./positional-resolver.js";
export { FlagValidator } from "./flag-validator.js";
export { HelpGenerator } from "./help-generator.js";
export { validateSpecText, validateSpecObject } from "./validate.js";
export {
  CliBuilderError,
  SpecError,
  SpecLimitError,
  SpecUnsafeTextError,
  ParseErrors,
  UnknownCommandPathError,
} from "./errors.js";
export { escapeText } from "./text-safety.js";
export { DEFAULT_LIMITS } from "./limits.js";
