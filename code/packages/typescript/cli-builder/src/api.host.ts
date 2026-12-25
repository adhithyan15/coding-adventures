/**
 * api.host.ts — the path-taking API, for applications.
 *
 * The core modules take spec TEXT and have no way to look at a path. Most
 * programs, though, have a spec file next to them and want one line:
 *
 *     new Parser("./my-tool.json", process.argv).parse()
 *
 * This module keeps that line working. Each class here is the core class with
 * the Node adapters of `node.host.ts` wired in, so importing it links host
 * access into the program. A library that must not have that access imports
 * `core.ts` instead and injects its own.
 *
 * @module api.host
 */

import { nodePathKind, readSpecFile } from "./node.host.js";
import { SpecError } from "./errors.js";
import type { ParseError } from "./errors.js";
import { Parser as CoreParser } from "./parser.js";
import type { ParserOptions } from "./parser.js";
import { escapeText } from "./text-safety.js";
import {
  PositionalResolver as CoreResolver,
  coerceValue as coreCoerceValue,
} from "./positional-resolver.js";
import { SpecLoader as CoreSpecLoader } from "./spec-loader.js";
import { validateWithLoader } from "./validate.js";
import type { ValidationResult } from "./validate.js";
import type { ArgDef, CliSpec, PathKindFn } from "./types.js";
import type { Limits } from "./limits.js";

/** A `SpecLoader` over a file. The file is read on the first `load()`. */
export class SpecLoader extends CoreSpecLoader {
  private readonly _filePath: string;

  constructor(specFilePath: string, options: { limits?: Partial<Limits> } = {}) {
    super("", options);
    this._filePath = specFilePath;
  }

  protected override readSpecText(): string {
    try {
      return readSpecFile(this._filePath, this.limits.maxSpecBytes);
    } catch (e) {
      // Node's message repeats the path; its short code says what happened.
      const code = (e as NodeJS.ErrnoException).code;
      throw new SpecError(`Failed to read ${this.describeSource()}: ${code}`);
    }
  }

  protected override describeSource(): string {
    return `spec file '${escapeText(this._filePath)}'`;
  }
}

/**
 * The core parser with Node's `pathKind` unless the caller injects another.
 * A string is a spec file path.
 */
export class Parser extends CoreParser {
  constructor(
    spec: string | CliSpec | CoreSpecLoader,
    argv: string[],
    options: ParserOptions = {},
  ) {
    super(typeof spec === "string" ? new SpecLoader(spec, options) : spec, argv, {
      ...options,
      pathKind: options.pathKind ?? nodePathKind,
    });
  }
}

/** The core resolver with Node's `pathKind` unless the caller injects another. */
export class PositionalResolver extends CoreResolver {
  constructor(
    argDefs: ArgDef[],
    options: { pathKind?: PathKindFn; maxErrors?: number } = {},
  ) {
    super(argDefs, { ...options, pathKind: options.pathKind ?? nodePathKind });
  }
}

/** `coerceValue` with Node's `pathKind` unless the caller injects another. */
export function coerceValue(
  raw: string,
  type: string,
  argId: string,
  context: string[],
  enumValues: string[] = [],
  pathKind: PathKindFn = nodePathKind,
): { value: unknown } | { error: ParseError } {
  return coreCoerceValue(raw, type, argId, context, enumValues, pathKind);
}

/**
 * Validate the spec file at `specFilePath`. Never throws: a file that cannot
 * be read, bad JSON and a broken rule are all reported in the result.
 *
 * @example
 * ```typescript
 * const result = validateSpec("./my-tool.json");
 * if (!result.valid) reporter.problem(result.errors[0]);
 * ```
 */
export function validateSpec(
  specFilePath: string,
  options: { limits?: Partial<Limits> } = {},
): ValidationResult {
  return validateWithLoader(new SpecLoader(specFilePath, options));
}
