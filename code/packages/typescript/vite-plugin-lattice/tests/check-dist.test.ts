/**
 * check-dist.test.ts — the built-output check, on in-memory files.
 */

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { checkDist, COMPILER_SYMBOLS, distDirectory } from "../check-dist.mjs";

function run(files: Array<{ name: string; text: string }>) {
  const info: string[] = [];
  const problems: string[] = [];
  const clean = checkDist(files, {
    info: (line: string) => info.push(line),
    problem: (line: string) => problems.push(line),
  });
  return { clean, info, problems };
}

describe("checkDist", () => {
  it("passes a bundle that carries only compiled CSS", () => {
    const result = run([{ name: "a.js", text: 'const css = ".lattice { color: red }";' }]);
    expect(result.clean).toBe(true);
    expect(result.problems).toEqual([]);
    expect(result.info).toHaveLength(1);
  });

  // Negative control: every symbol must be able to fail the check by itself.
  for (const symbol of COMPILER_SYMBOLS) {
    it(`fails a bundle containing ${symbol}`, () => {
      const result = run([
        { name: "ok.js", text: "1" },
        { name: "bad.js", text: `x="${symbol}"` },
      ]);
      expect(result.clean).toBe(false);
      expect(result.problems).toHaveLength(1);
      expect(result.problems[0]).toContain("bad.js");
      expect(result.info).toEqual([]);
    });
  }

  it("names four markers", () => {
    expect([...COMPILER_SYMBOLS]).toEqual([
      "lattice_block",
      "mixin_definition",
      "Undefined mixin '",
      "List index must be 1 or greater",
    ]);
    expect(Object.isFrozen(COMPILER_SYMBOLS)).toBe(true);
  });

  // Positive control: what another grammar-based parser leaves in a bundle.
  it("passes an app that ships a different grammar-based parser", () => {
    const otherParser =
      'class GrammarLexer{}class LexerError extends Error{}class GrammarParser{}' +
      'throw new LexerError("Unexpected character");const rules=["qualified_rule","block","declaration"];';
    expect(run([{ name: "app.js", text: otherParser }]).clean).toBe(true);
  });

  // A marker the compiler no longer contains would pass every bundle.
  it("still finds each marker in the compiler's own sources", () => {
    const sibling = (file: string) => readFileSync(new URL(`../../${file}`, import.meta.url), "utf8");
    const sources = [
      "lattice-parser/src/_grammar.ts",
      "lattice-ast-to-css/src/errors.ts",
      "lattice-ast-to-css/src/values.ts",
    ]
      .map(sibling)
      .join("\n");
    expect(COMPILER_SYMBOLS.filter((symbol: string) => !sources.includes(symbol))).toEqual([]);
  });

  it("fails a page with an inline <style>", () => {
    for (const tag of ["<style>a{}</style>", '<STYLE type="text/css">', "<style/>"]) {
      const result = run([
        { name: "a.js", text: "1" },
        { name: "index.html", text: `<head>${tag}</head>` },
      ]);
      expect(result.clean).toBe(false);
      expect(result.problems[0]).toContain("index.html");
    }
  });

  it("passes a page that links its stylesheet", () => {
    const html = '<head><link rel="stylesheet" data-lattice href="./a.css"></head>';
    expect(run([{ name: "a.js", text: "1" }, { name: "index.html", text: html }]).clean).toBe(true);
  });

  it("fails a script that still carries the style injector", () => {
    const result = run([{ name: "a.js", text: 'style.setAttribute("data-lattice","")' }]);
    expect(result.clean).toBe(false);
    expect(result.problems[0]).toContain("injected from JavaScript");
  });

  it("fails when there is no script to check", () => {
    expect(run([]).clean).toBe(false);
    expect(run([{ name: "index.html", text: "<p></p>" }]).clean).toBe(false);
  });
});

describe("distDirectory", () => {
  const cwd = path.posix.resolve("/work/app");
  const host = (links: string[] = []) => ({
    path: path.posix,
    isSymlink: (entry: string) => links.includes(entry),
  });
  const refused = (argument: string | undefined, links: string[] = []) => {
    expect(() => distDirectory(argument, cwd, host(links))).toThrowError(/usage|refusing/);
  };

  it("accepts a directory below the working directory", () => {
    expect(distDirectory("dist", cwd, host())).toBe("/work/app/dist");
    expect(distDirectory("/work/app/out/web", cwd, host())).toBe("/work/app/out/web");
  });

  it("requires the argument", () => {
    refused(undefined);
    refused("");
  });

  it("refuses '..' and anything outside the working directory", () => {
    for (const argument of ["..", "../other", "dist/../..", "a\\..\\b", "/etc", "/work/app-2/dist", "."]) {
      refused(argument);
    }
  });

  it("refuses a symlink at any step", () => {
    refused("dist", ["/work/app/dist"]);
    refused("out/web", ["/work/app/out"]);
  });

  it("refuses another Windows drive", () => {
    const windows = { path: path.win32, isSymlink: () => false };
    expect(() => distDirectory("D:\\x", "C:\\work", windows)).toThrowError(/refusing/);
    expect(distDirectory("dist", "C:\\work", windows)).toBe("C:\\work\\dist");
  });

  it("is enforced by the command line", () => {
    const cli = fileURLToPath(new URL("../check-dist-cli.mjs", import.meta.url));
    for (const args of [[], [".."]]) {
      const result = spawnSync(process.execPath, [cli, ...args], { encoding: "utf8" });
      expect(result.status).toBe(1);
      expect(result.stderr).toContain("check-dist: ");
    }
  });
});
