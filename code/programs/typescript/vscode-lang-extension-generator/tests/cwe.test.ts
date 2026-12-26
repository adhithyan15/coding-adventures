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
  buildReadme,
  DEFAULT_LIMITS,
  escapeMarkdown,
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

/** Characters chosen to break out of literals and paths. */
const HOSTILE = [..." -_/\\\"'`${}()*;<>\n\r\u2028\u0000é"];

/**
 * Strings that are mostly what a validator accepts, with a hostile character
 * now and then, so that both sides of each check are exercised.
 */
function mostly(accepted: string, repeat: number): Gen<string> {
  const good = [...accepted.repeat(repeat)];
  const alphabet = [...good, ...HOSTILE];
  return Gen.list(1, 12, Gen.integer(0, alphabet.length - 1)).map((indices) =>
    indices.map((i) => alphabet[Number(i)]).join(""),
  );
}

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
    let accepted = 0;
    let runs = 0;
    assertProperty(mostly("abcxyzABC0189abcxyzABC0189.", 20), (value) => {
      const disk = new MemoryFiles();
      runs += 1;
      try {
        generate(options({ fileExtensions: [`.${value}`] }), disk);
      } catch {
        return disk.mutations.length === 0;
      }
      accepted += 1;
      return [...disk.files.keys()].every((p) => path.resolve(p).startsWith(`${OUT}/`));
    }, { numTests: 300, seed: 22n });
    expect(accepted * 2).toBeGreaterThanOrEqual(runs);
  });
});

describe("CWE-94: values cannot become code in the generated extension", () => {
  const parses = (generated: Gen<string>, set: (v: string) => Partial<GeneratorOptions>, seed: bigint) => {
    let accepted = 0;
    let runs = 0;
    assertProperty(generated, (value) => {
      const candidate = options(set(value));
      runs += 1;
      try {
        validateOptions(candidate);
      } catch {
        return true;
      }
      accepted += 1;
      return syntaxErrors(buildLspTs(candidate)) === 0 && syntaxErrors(buildDapTs(candidate)) === 0;
    }, { numTests: 300, seed });
    expect(accepted * 2).toBeGreaterThanOrEqual(runs);
  };

  it("CWE-94: any accepted language name still parses as TypeScript", () => {
    parses(mostly("abcTXZ019abcTXZ019 .+#-_", 20), (v) => ({ languageName: v }), 94n);
  });

  it("CWE-94: any accepted description still parses as TypeScript", () => {
    parses(mostly("abcTXZ019 .,:!?-", 20), (v) => ({ description: v }), 96n);
  });

  it("CWE-94: any accepted binary name still parses as TypeScript", () => {
    parses(mostly("abcTXZ019_./-", 20), (v) => ({ lspBinary: v, dapBinary: v }), 95n);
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
      // Without the length ceilings, so that the patterns themselves run.
      const limits = { ...DEFAULT_LIMITS, maxLanguageIdLength: long * 3, maxExtensionLength: long * 3 };
      expect(() => validateOptions(options(bad), limits)).toThrow();
    }
  });

  it("CWE-674: a 100,000-deep spec is reported, not a crash", async () => {
    const deep = `{"keywords":${"[".repeat(100_000)}${"]".repeat(100_000)}}`;
    const { code, host } = await runWithSpec(deep);
    expect(code).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });
});

describe("CWE-59: the output path is never followed through a link", () => {
  it("CWE-59: a link at the destination is refused and nothing is touched", () => {
    const disk = new MemoryFiles();
    disk.dirs.add("/work");
    disk.links.add(OUT);
    expect(() => generate(options(), disk)).toThrow(/symbolic link or junction/);
    expect(disk.mutations).toEqual([]);
  });

  for (const spelled of [`${OUT}/`, `${OUT}//`, "/work/./out"]) {
    it(`CWE-59: ... also when spelled ${spelled}`, () => {
      const disk = new MemoryFiles();
      disk.dirs.add("/work");
      disk.links.add(OUT);
      expect(() => generate(options({ outputDir: spelled }), disk)).toThrow(/symbolic link/);
      expect(disk.mutations).toEqual([]);
    });
  }

  it("CWE-59: a parent swapped for a link while being created is refused", () => {
    const disk = new MemoryFiles();
    const create = disk.createDirectory.bind(disk);
    const swapping = Object.assign(failingOn(disk, "kind", "unused", Infinity), {
      createDirectory: (dir: string) => {
        disk.links.add(dir);
        create(dir);
      },
    });
    expect(() => generate(options(), swapping)).toThrow(/became a symbolic link/);
    expect([...disk.files.keys()]).toEqual([]);
  });
});

describe("CWE-367: what appears between the check and the write is not overwritten", () => {
  it("CWE-367: a destination created during writing is refused and kept", () => {
    const disk = new MemoryFiles();
    const write = disk.writeNewFile.bind(disk);
    const racing = Object.assign(failingOn(disk, "kind", "unused", Infinity), {
      writeNewFile: (file: string, content: string) => {
        if (!disk.files.has(`${OUT}/theirs`)) disk.seed(`${OUT}/theirs`, "theirs");
        write(file, content);
      },
    });
    expect(() => generate(options(), racing)).toThrow(/already exists/);
    expect([...disk.files]).toEqual([[`${OUT}/theirs`, "theirs"]]);
  });

  it("CWE-367: a squatted staging name fails and the squatter's directory is kept", () => {
    const disk = new MemoryFiles();
    disk.seed("/work/.out.staging-1/theirs", "theirs");
    expect(() => generate(options(), disk)).toThrow(/EEXIST/);
    expect([...disk.files]).toEqual([["/work/.out.staging-1/theirs", "theirs"]]);
    expect(disk.mutations.filter((m) => m.startsWith("remove"))).toEqual([]);
  });

  it("CWE-367: an existing empty directory is refused", () => {
    const disk = new MemoryFiles();
    disk.dirs.add("/work");
    disk.dirs.add(OUT);
    expect(() => generate(options(), disk)).toThrow(/already exists/);
    expect(disk.mutations).toEqual([]);
  });

  it("CWE-367: a parent someone else creates first is accepted", () => {
    const disk = new MemoryFiles();
    const create = disk.createDirectory.bind(disk);
    const beaten = Object.assign(failingOn(disk, "kind", "unused", Infinity), {
      createDirectory: (dir: string) => {
        if (dir === "/work") disk.dirs.add(dir);
        create(dir);
      },
    });
    generate(options(), beaten);
    expect(disk.files.has(`${OUT}/package.json`)).toBe(true);
  });
});

describe("CWE-703: a failed generation leaves nothing behind", () => {
  // 14 files: the first, a middle one, the last; then the other operations.
  const faults = [
    ["writeNewFile", 1],
    ["writeNewFile", 7],
    ["writeNewFile", 14],
    ["createDirectory", 3],
    ["rename", 1],
  ] as const;
  for (const [operation, nth] of faults) {
    it(`CWE-703: ${operation} fails on call ${nth}: no output, no staging`, () => {
      const disk = new MemoryFiles();
      disk.seed("/work/neighbour", "mine");
      expect(() => generate(options(), failingOn(disk, operation, "ENOSPC", nth))).toThrow(
        /ENOSPC/,
      );
      expect([...disk.files]).toEqual([["/work/neighbour", "mine"]]);
      expect(disk.kind(OUT)).toBe("absent");
      expect(disk.mutations.filter((m) => m.startsWith("remove"))).toEqual([
        "remove /work/.out.staging-1",
      ]);
    });
  }

  it("CWE-703: when cleanup also fails, both errors and the leftover are named", () => {
    const disk = new MemoryFiles();
    const files = failingOn(failingOn(disk, "writeNewFile", "ENOSPC", 3), "removeTree", "EBUSY");
    expect(() => generate(options(), files)).toThrow(/ENOSPC.*staging-1.*could not be removed: EBUSY/);
    expect(disk.kind(OUT)).toBe("absent");
  });

  it("CWE-703: a parent that cannot be created surfaces that error", () => {
    const disk = new MemoryFiles();
    expect(() => generate(options(), failingOn(disk, "createDirectory", "EROFS"))).toThrow(/EROFS/);
    expect([...disk.files.keys()]).toEqual([]);
  });
});

describe("CWE-400 and CWE-770: untrusted input has ceilings", () => {
  const words = (n: number): string[] => Array.from({ length: n }, (_, i) => `k${i}`);

  it("CWE-400: a spec over 1 MiB is refused before it is parsed", async () => {
    // Not JSON at all: a parser that ran would say so instead.
    const { code, host } = await runWithSpec("{".repeat(DEFAULT_LIMITS.maxSpecBytes + 1));
    expect(code).toBe(1);
    expect(host.err.join("")).toMatch(/larger than 1048576 bytes/);
    expect(host.disk.mutations).toEqual([]);
  });

  it("CWE-400: the limit counts bytes, not characters", () => {
    const disk = new MemoryFiles();
    disk.seed("/s", `{"languageName":"${"é".repeat(40)}"}`);
    const limits = { ...DEFAULT_LIMITS, maxSpecBytes: 90 };
    expect(() => loadLanguageSpec("/s", disk, limits)).toThrow(/larger than 90 bytes/);
  });

  it("CWE-400: the reader is told where to stop", () => {
    const asked: number[] = [];
    loadLanguageSpec("/s", { readText: (_p, max) => (asked.push(max), "{}") });
    expect(asked).toEqual([1_048_576]);
  });

  it("CWE-770: exactly 10,000 keywords pass and one more is refused", () => {
    validateOptions(options({ keywords: words(10_000) }));
    expect(() => validateOptions(options({ keywords: words(10_001) }))).toThrow(
      /more than 10000 keywords/,
    );
  });

  it("CWE-770: a spec with too many keywords writes nothing", async () => {
    const { code, host } = await runWithSpec(JSON.stringify({ ...base, keywords: words(10_001) }));
    expect(code).toBe(1);
    expect(host.err.join("")).toMatch(/more than 10000 keywords/);
    expect(host.disk.mutations).toEqual([]);
  });

  it("CWE-770: keywords are capped at 256 characters", () => {
    const value = (n: number) => options({ keywords: ["k".repeat(n)] });
    validateOptions(value(256));
    expect(() => validateOptions(value(257))).toThrow(/longer than 256 characters/);
  });

  for (const field of ["lineComment", "blockCommentStart", "blockCommentEnd"] as const) {
    it(`CWE-770: ${field} is capped at 8 characters, and sized before it is parsed`, () => {
      const value = (n: number) => options({ [field]: ";".repeat(n) });
      validateOptions(value(8));
      expect(() => validateOptions(value(9))).toThrow(/1 to 8 punctuation/);
      expect(() => validateOptions(value(257))).toThrow(/longer than 256 characters/);
    });
  }

  it("CWE-770: a host can tighten the limits", async () => {
    const host = fakeHost(CLI_SPEC, { limits: { maxKeywords: 1 } });
    const argv = [
      "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
      "--keywords", "a,b", "--dap-binary", "d", "--output-dir", OUT,
    ];
    expect(await main(argv, host)).toBe(1);
    expect(host.err.join("")).toMatch(/more than 1 keywords/);
  });
});

describe("CWE-79: a language name cannot carry markup", () => {
  const payloads = [
    "<script>alert(1)</script>",
    "<img src=x onerror=alert(1)>",
    "[click](javascript:alert(1))",
    "![x](https://example.invalid/p.png)",
    "Twig &lt;b&gt;",
    "Twig | a |",
    " Twig",
    "T".repeat(65),
  ];
  for (const payload of payloads) {
    it(`CWE-79: refuses ${JSON.stringify(payload.slice(0, 40))}`, () => {
      const disk = new MemoryFiles();
      expect(() => generate(options({ languageName: payload }), disk)).toThrow(/languageName/);
      expect(disk.mutations).toEqual([]);
    });
  }

  it("CWE-79: real language names are accepted", () => {
    for (const name of ["Twig", "C++", "F#", "Objective-C", "Visual Basic.NET", "T".repeat(64)]) {
      validateOptions(options({ languageName: name }));
    }
  });

  it("CWE-79: the README escapes markup even if validation were bypassed", () => {
    const readme = buildReadme(options({ languageName: "<script>[a](b)`c`</script>" }));
    expect(readme).not.toContain("<script>");
    expect(readme).not.toContain("[a](b)");
    expect(readme).toContain("&lt;script&gt;\\[a\\]\\(b\\)\\`c\\`");
    expect(escapeMarkdown("a_b#c & d")).toBe("a\\_b\\#c &amp; d");
  });
});

describe("CWE-703: failing collaborators end in a message and exit status 1", () => {
  const argv = [
    "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
    "--dap-binary", "d", "--output-dir", OUT,
  ];
  const faults = [
    ["kind", "EACCES", 1],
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
