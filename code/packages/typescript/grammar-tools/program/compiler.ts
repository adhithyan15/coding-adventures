import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, extname } from "node:path";

import {
  compileParserGrammar,
  compileTokenGrammar,
  crossValidate,
  parseParserGrammar,
  parseTokenGrammar,
  validateParserGrammar,
  validateTokenGrammar,
} from "../src/index.js";

export type GrammarSourceKind = "tokens" | "grammar";

export interface CompileGrammarSourceOptions {
  readonly kind?: GrammarSourceKind;
  readonly sourcePath?: string;
  readonly validate?: boolean;
  readonly tokenSource?: string;
}

export interface CompileGrammarFileOptions extends Omit<CompileGrammarSourceOptions, "tokenSource"> {
  readonly outputPath?: string;
  readonly tokensPath?: string;
}

export function inferGrammarSourceKind(sourcePath: string): GrammarSourceKind {
  const extension = extname(sourcePath);
  if (extension === ".tokens") return "tokens";
  if (extension === ".grammar") return "grammar";
  throw new Error(`Cannot infer grammar kind from ${sourcePath}; pass --kind tokens or --kind grammar`);
}

export function compileGrammarSource(
  source: string,
  options: CompileGrammarSourceOptions = {}
): string {
  const kind = options.kind ?? inferGrammarSourceKind(requiredSourcePath(options.sourcePath));
  const sourcePath = options.sourcePath ?? "";

  if (kind === "tokens") {
    if (options.tokenSource !== undefined) {
      throw new Error("A companion token catalogue may only be supplied for a parser grammar");
    }
    const grammar = parseTokenGrammar(source);
    if (options.validate) requireValidGrammar(validateTokenGrammar(grammar));
    return compileTokenGrammar(grammar, sourcePath);
  }

  const grammar = parseParserGrammar(source);
  if (options.tokenSource !== undefined) {
    const tokens = parseTokenGrammar(options.tokenSource);
    requireValidGrammar([
      ...validateTokenGrammar(tokens),
      ...validateParserGrammar(grammar),
      ...crossValidate(tokens, grammar).filter((issue) => issue.startsWith("Error:")),
    ]);
  } else if (options.validate) {
    requireValidGrammar(validateParserGrammar(grammar));
  }

  return compileParserGrammar(grammar, sourcePath);
}

export async function compileGrammarFile(
  inputPath: string,
  options: CompileGrammarFileOptions = {}
): Promise<string> {
  const source = await readFile(inputPath, "utf8");
  const tokenSource = options.tokensPath === undefined ? undefined : await readFile(options.tokensPath, "utf8");
  const code = compileGrammarSource(source, {
    kind: options.kind,
    sourcePath: options.sourcePath ?? inputPath,
    validate: options.validate,
    tokenSource,
  });

  if (options.outputPath !== undefined) {
    await mkdir(dirname(options.outputPath), { recursive: true });
    await writeFile(options.outputPath, code, "utf8");
  }

  return code;
}

function requireValidGrammar(issues: readonly string[]): void {
  if (issues.length > 0) {
    throw new Error(`Grammar validation failed:\n${issues.join("\n")}`);
  }
}

function requiredSourcePath(sourcePath: string | undefined): string {
  if (sourcePath === undefined || sourcePath.length === 0) {
    throw new Error("Grammar kind is required when no sourcePath is provided");
  }
  return sourcePath;
}
