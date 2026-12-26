/**
 * Hostile input and hostile collaborators, one block per CWE class.
 *
 * The untrusted input is the `--language-spec` document and the flag values;
 * what they can reach is file paths, generated TypeScript that VS Code will
 * execute, a generated regular expression and generated JSON.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import {
  buildDapTs,
  buildLanguageConfiguration,
  buildLspTs,
  buildTextMateGrammar,
  generate,
  loadLanguageSpec,
  main,
  validateOptions,
  type GeneratorOptions,
} from "../src/generator.js";
import { failingOn, fakeHost, MemoryFiles } from "./fakes.js";

const CLI_SPEC = fs.readFileSync(
  path.join(
    path.dirname(fileURLToPath(import.meta.url)),
    "..", "..", "..", "vscode-lang-extension-generator.json",
  ),
  "utf-8",
);

const OUT = "/work/out";

function options(overrides: Partial<GeneratorOptions> = {}): GeneratorOptions {
  return {
    languageId: "twig",
    languageName: "Twig",
    fileExtensions: [".twig"],
    lspBinary: "twig-lsp-server",
    dapBinary: "twig-dap",
    outputDir: OUT,
    lineComment: ";",
    blockCommentStart: "",
    blockCommentEnd: "",
    keywords: ["define"],
    description: "",
    extensionVersion: "0.1.0",
    ...overrides,
  };
}

/** Run the command against a spec document that exists only in memory. */
async function runWithSpec(spec: string) {
  const host = fakeHost(CLI_SPEC);
  host.disk.seed("/spec.json", spec);
  const code = await main(
    ["--language-spec", "/spec.json", "--dap-binary", "d", "--output-dir", OUT],
    host,
  );
  return { code, host };
}

const base = { languageId: "x", languageName: "X", fileExtensions: ["x"] };

/** A string drawn from an alphabet chosen to break out of literals. */
const HOSTILE = [..."aZ9 .-_/\\\"'`${}()*;<>\n\r\u2028\u0000é"];
const hostileText = Gen.list(1, 12, Gen.integer(0, HOSTILE.length - 1)).filter(() => true);
const text = (indices: bigint[]): string => indices.map((i) => HOSTILE[Number(i)]).join("");

/** Syntax errors TypeScript reports for one generated module. */
function syntaxErrors(source: string): number {
  const result = ts.transpileModule(source, { reportDiagnostics: true });
  return result.diagnostics?.length ?? 0;
}

describe("CWE-20: a language spec of the wrong shape is refused before anything is written", () => {
  const cases: Array<[string, string, RegExp]> = [
    ["null", "null", /must contain a JSON object/],
    ["a number", "7", /must contain a JSON object/],
    ["an array", "[]", /must contain a JSON object/],
    ["non-string keywords", JSON.stringify({ ...base, keywords: ["a", 7] }), /keywords must hold only strings/],
    ["non-string extensions", JSON.stringify({ ...base, fileExtensions: [null] }), /fileExtensions must hold only strings/],
    ["non-string block comment", JSON.stringify({ ...base, blockComment: [1, 2] }), /blockComment must hold only strings/],
    ["an empty keyword", JSON.stringify({ ...base, keywords: [""] }), /keyword must be a non-empty string/],
  ];
  for (const [name, spec, message] of cases) {
    it(`CWE-20: ${name}`, async () => {
      const { code, host } = await runWithSpec(spec);
      expect(code).toBe(1);
      expect(host.err.join("")).toMatch(message);
      expect(host.disk.mutations).toEqual([]);
    });
  }

  it("CWE-20: generate itself refuses non-string keywords and leaves the disk alone", () => {
    const disk = new MemoryFiles();
    expect(() => generate(options({ keywords: [1 as unknown as string] }), disk)).toThrow(
      /non-empty string/,
    );
    expect(disk.mutations).toEqual([]);
  });
});

describe("CWE-22: no input writes outside --output-dir", () => {
  for (const extension of ["/../../etc/x", "./x", ".x/../../y", ".\\..\\y", "..", ".x\u0000y"]) {
    it(`CWE-22: refuses the extension ${JSON.stringify(extension)}`, async () => {
      const { code, host } = await runWithSpec(
        JSON.stringify({ ...base, fileExtensions: [extension] }),
      );
      expect(code).toBe(1);
      expect(host.disk.mutations).toEqual([]);
    });
  }

  it("CWE-22: refuses a language id that walks up", () => {
    const disk = new MemoryFiles();
    expect(() => generate(options({ languageId: "../../x" }), disk)).toThrow(/languageId/);
    expect(disk.mutations).toEqual([]);
  });

  it("CWE-22: every accepted extension stays inside the output directory", () => {
    assertProperty(hostileText, (indices) => {
      const disk = new MemoryFiles();
      try {
        generate(options({ fileExtensions: [`.${text(indices)}`] }), disk);
      } catch {
        return disk.mutations.length === 0;
      }
      return [...disk.files.keys()].every((p) => path.resolve(p).startsWith(`${OUT}/`));
    }, { numTests: 300, seed: 22n });
  });
});

describe("CWE-94: values cannot become code in the generated extension", () => {
  it("CWE-94: any accepted language name or description still parses as TypeScript", () => {
    assertProperty(hostileText, (indices) => {
      const value = options({ languageName: text(indices) });
      try {
        validateOptions(value);
      } catch {
        return true;
      }
      return syntaxErrors(buildLspTs(value)) === 0 && syntaxErrors(buildDapTs(value)) === 0;
    }, { numTests: 300, seed: 94n });
  });

  it("CWE-94: any accepted binary name still parses as TypeScript", () => {
    assertProperty(hostileText, (indices) => {
      const value = options({ lspBinary: text(indices), dapBinary: text(indices) });
      try {
        validateOptions(value);
      } catch {
        return true;
      }
      return syntaxErrors(buildLspTs(value)) === 0 && syntaxErrors(buildDapTs(value)) === 0;
    }, { numTests: 300, seed: 95n });
  });

  it("CWE-94: the syntax check can fail", () => {
    expect(syntaxErrors('const a = "x"; process.exit(1)"')).toBeGreaterThan(0);
  });

  it("CWE-94: refuses a binary name that closes the doc comment", () => {
    expect(() => validateOptions(options({ lspBinary: "a*/evil()" }))).toThrow(/lspBinary/);
  });
});

describe("CWE-93: a comment marker cannot start a new line of the sample source", () => {
  for (const lineBreak of ["\n", "\r", "\u2028", "\u2029"]) {
    for (const field of ["lineComment", "blockCommentStart", "blockCommentEnd"] as const) {
      it(`CWE-93: ${field} with U+${lineBreak.charCodeAt(0).toString(16).padStart(4, "0")}`, () => {
        const disk = new MemoryFiles();
        expect(() => generate(options({ [field]: `;${lineBreak}evil()` }), disk)).toThrow(
          /line breaks/,
        );
        expect(disk.mutations).toEqual([]);
      });
    }
  }
});

describe("CWE-74: keywords and markers are literals in the generated grammar", () => {
  it("CWE-74: a keyword matches itself and nothing its metacharacters would", () => {
    const keywords = ["a.b", "(x+)+$", "[z]", "p|q"];
    const grammar = JSON.parse(buildTextMateGrammar(options({ keywords }))!);
    const pattern = grammar.patterns.find((p: { name: string }) => p.name === "keyword.control.twig");
    const inner = new RegExp(`^${pattern.match.slice(2, -2)}$`);
    for (const k of keywords) expect(inner.test(k)).toBe(true);
    for (const other of ["axb", "xx", "z", "p", "q"]) expect(inner.test(other)).toBe(false);
  });

  it("CWE-74: JSON metacharacters in a comment marker stay inside one string", () => {
    const marker = '","evil":"';
    const config = JSON.parse(buildLanguageConfiguration(options({ lineComment: marker })));
    expect(config.comments).toEqual({ lineComment: marker });
  });
});

describe("CWE-1321: a spec cannot reach Object.prototype", () => {
  it("CWE-1321: __proto__ and constructor members are ignored", () => {
    const disk = new MemoryFiles();
    disk.seed("/s", '{"__proto__":{"polluted":1},"constructor":{"prototype":{"polluted":1}}}');
    expect(loadLanguageSpec("/s", disk)).toEqual({});
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });
});

describe("CWE-1333 and CWE-674: long and deep hostile input ends", () => {
  it("CWE-1333: validators answer for 200,000-character near-misses", () => {
    const long = 200_000;
    for (const bad of [
      { languageId: `a${"-".repeat(long)}!` },
      { fileExtensions: [`.${"a.".repeat(long)}!`] },
      { lspBinary: `${"a/".repeat(long)} ` },
      { languageName: `${"$".repeat(long)}{` },
    ]) {
      expect(() => validateOptions(options(bad))).toThrow();
    }
  });

  it("CWE-674: a 100,000-deep spec is reported, not a crash", async () => {
    const deep = `{"keywords":${"[".repeat(100_000)}${"]".repeat(100_000)}}`;
    const { code, host } = await runWithSpec(deep);
    expect(code).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });
});

describe("CWE-367 and CWE-59: a file planted after the emptiness check is not overwritten", () => {
  it("CWE-367: the exclusive write fails and the planted content survives", () => {
    const disk = new MemoryFiles();
    const planted = `${OUT}/package.json`;
    disk.seed(planted, "planted");
    // A racing writer: the listing still says the directory is empty.
    const racing = {
      listEntries: () => [],
      createDirectory: (dir: string) => disk.createDirectory(dir),
      writeNewFile: (file: string, content: string) => disk.writeNewFile(file, content),
    };
    expect(() => generate(options(), racing)).toThrow(/EEXIST/);
    expect(disk.readText(planted)).toBe("planted");
  });
});

describe("CWE-703: failing collaborators end in a message and exit status 1", () => {
  const argv = [
    "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
    "--dap-binary", "d", "--output-dir", OUT,
  ];
  const faults = [
    ["listEntries", "EACCES", 1],
    ["createDirectory", "EROFS", 1],
    ["writeNewFile", "ENOSPC", 1],
    ["writeNewFile", "EIO", 5],
  ] as const;
  for (const [operation, message, nth] of faults) {
    it(`CWE-703: ${operation} fails with ${message} on call ${nth}`, async () => {
      const host = fakeHost(CLI_SPEC);
      host.files = failingOn(host.disk, operation, message, nth);
      expect(await main(argv, host)).toBe(1);
      expect(host.err.join("")).toContain(message);
      expect(host.out).toEqual([]);
    });
  }

  it("CWE-703: an unreadable language spec", async () => {
    const host = fakeHost(CLI_SPEC, {
      source: { readText: () => { throw "EPERM (not an Error)"; } },
    });
    expect(await main(["--language-spec", "/s", "--output-dir", OUT], host)).toBe(1);
    expect(host.err.join("")).toContain("EPERM");
  });

  it("CWE-703: the command's own spec file cannot be read", async () => {
    const host = fakeHost(CLI_SPEC, {
      readCliSpec: () => { throw new Error("ENOENT: cli spec"); },
    });
    expect(await main(argv, host)).toBe(1);
    expect(host.err.join("")).toContain("ENOENT: cli spec");
  });

  it("CWE-703: the command's own spec file is malformed", async () => {
    const host = fakeHost("{ not json");
    expect(await main(argv, host)).toBe(1);
    expect(host.err.length).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });

  it("CWE-703: --version reports through the injected reporter", async () => {
    const host = fakeHost(CLI_SPEC);
    expect(await main(["--version"], host)).toBe(0);
    expect(host.out.join("")).toContain("0.1.0");
  });
});
