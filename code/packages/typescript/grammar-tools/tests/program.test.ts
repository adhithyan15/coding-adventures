import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import {
  compileGrammarFile,
  compileGrammarSource,
  inferGrammarSourceKind,
} from "../program/compiler.js";

describe("grammar-tools program compiler", () => {
  it("infers grammar kind from standard extensions", () => {
    expect(inferGrammarSourceKind("json.tokens")).toBe("tokens");
    expect(inferGrammarSourceKind("json.grammar")).toBe("grammar");
  });

  it("compiles any token grammar source to a static TypeScript module", () => {
    const code = compileGrammarSource("NAME = /[a-z]+/\nkeywords:\n  if\n", {
      kind: "tokens",
      sourcePath: "example.tokens",
    });

    expect(code).toContain("Source: example.tokens");
    expect(code).toContain("export const TOKEN_GRAMMAR");
    expect(code).toContain("NAME");
    expect(code).toContain("if");
  });

  it("compiles any parser grammar source to a static TypeScript module", () => {
    const code = compileGrammarSource("value = NUMBER ;\n", {
      kind: "grammar",
      sourcePath: "example.grammar",
    });

    expect(code).toContain("Source: example.grammar");
    expect(code).toContain("export const PARSER_GRAMMAR");
    expect(code).toContain("value");
  });

  it("validates token and parser definitions before emitting on request", () => {
    const duplicate = 'NUMBER = "1"\nNUMBER = "2"\n';
    expect(compileGrammarSource(duplicate, { kind: "tokens" })).toContain("TOKEN_GRAMMAR");
    expect(() => compileGrammarSource(duplicate, { kind: "tokens", validate: true }))
      .toThrow(/duplicate token name/i);
    expect(() => compileGrammarSource("value = missing ;\n", { kind: "grammar", validate: true }))
      .toThrow(/undefined rule reference/i);
  });

  it("checks a parser grammar against its token catalogue", () => {
    const source = "value = NUMBER EOF ;\n";
    const tokenSource = 'NUMBER = "1"\nUNUSED = "*"\n';
    const code = compileGrammarSource(source, { kind: "grammar", tokenSource });
    expect(code).toBe(compileGrammarSource(source, { kind: "grammar" }));
    expect(() => compileGrammarSource("value = WORD ;\n", { kind: "grammar", tokenSource }))
      .toThrow(/token 'WORD'.*not defined/i);
    expect(() => compileGrammarSource(tokenSource, { kind: "tokens", tokenSource }))
      .toThrow(/only be supplied for a parser grammar/i);
  });

  it("preserves an existing output when its token catalogue does not match", async () => {
    const dir = await mkdtemp(join(tmpdir(), "grammar-tools-validation-"));
    try {
      const inputPath = join(dir, "example.grammar");
      const tokensPath = join(dir, "example.tokens");
      const outputPath = join(dir, "grammar.ts");
      await writeFile(inputPath, "value = NUMBER ;\n");
      await writeFile(tokensPath, 'WORD = "hello"\n');
      await writeFile(outputPath, "previous module\n");
      await expect(compileGrammarFile(inputPath, { tokensPath, outputPath }))
        .rejects.toThrow(/token 'NUMBER'.*not defined/i);
      expect(await readFile(outputPath, "utf8")).toBe("previous module\n");

      await writeFile(tokensPath, "NUMBER = /[0-9]+/\n");
      const compiled = await compileGrammarFile(inputPath, { tokensPath, outputPath });
      expect(await readFile(outputPath, "utf8")).toBe(compiled);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it("wires validation through CLI Builder for both grammar kinds", async () => {
    const dir = await mkdtemp(join(tmpdir(), "grammar-tools-cli-"));
    try {
      const input = join(dir, "example.grammar");
      const tokens = join(dir, "example.tokens");
      await writeFile(input, "value = NUMBER ;\n");
      await writeFile(tokens, 'NUMBER = "1"\n');
      const run = (...args: string[]) => spawnSync(process.execPath, [
        "--experimental-transform-types", "--import", "./tests/resolve-ts.mjs", "program/index.ts", ...args,
      ], { encoding: "utf8" });

      const tokenResult = run("compile-tokens", tokens, "--validate");
      expect(tokenResult.status).toBe(0);
      expect(tokenResult.stdout).toContain("TOKEN_GRAMMAR");
      const parserResult = run("compile", input, "--tokens", tokens);
      expect(parserResult.status).toBe(0);
      expect(parserResult.stdout).toContain("PARSER_GRAMMAR");

      await writeFile(input, "value = UNKNOWN ;\n");
      const refused = run("compile-grammar", input, "--tokens", tokens);
      expect(refused.status).toBe(1);
      expect(refused.stderr).toContain("references token 'UNKNOWN'");
      expect(refused.stdout).toBe("");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it("writes compiled modules for files", async () => {
    const dir = await mkdtemp(join(tmpdir(), "grammar-tools-"));
    try {
      const outputPath = join(dir, "generated", "token-grammar.ts");
      await compileGrammarFile("../../../grammars/macsyma/macsyma.tokens", { outputPath });
      const generated = await readFile(outputPath, "utf8");

      expect(generated).toContain("Source: ../../../grammars/macsyma/macsyma.tokens");
      expect(generated).toContain("export const TOKEN_GRAMMAR");
      expect(generated).toContain("COLONEQ");
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  it("keeps the CLI entrypoint wired through cli-builder", async () => {
    const source = await readFile("program/index.ts", "utf8");
    const spec = await readFile("program/grammar-tools.cli.json", "utf8");

    expect(source).toContain("@coding-adventures/cli-builder");
    expect(source).toContain("new Parser");
    expect(spec).toContain("\"compile\"");
    expect(spec).toContain("\"compile-tokens\"");
    expect(spec).toContain("\"compile-grammar\"");
  });
});
