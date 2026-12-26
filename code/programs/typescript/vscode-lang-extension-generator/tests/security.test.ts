/**
 * Regression tests for the findings of the security review of this package.
 * Each block names the CWE and states the attack it closes.
 */
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { afterEach, beforeEach, describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  buildDapTs,
  buildLanguageConfiguration,
  buildLspTs,
  buildPackageJson,
  DEFAULT_LIMITS,
  generate,
  main,
  validateOptions,
  type GeneratorOptions,
} from "../src/generator.js";
import { nodeHost } from "../src/node-host.js";
import { fakeHost, MemoryFiles } from "./fakes.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CLI_SPEC = fs.readFileSync(
  path.join(HERE, "..", "..", "..", "vscode-lang-extension-generator.json"),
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

async function runWithSpec(spec: object) {
  const host = fakeHost(CLI_SPEC);
  host.disk.seed("/spec.json", JSON.stringify(spec));
  const code = await main(
    ["--language-spec", "/spec.json", "--dap-binary", "d", "--output-dir", OUT],
    host,
  );
  return { code, host };
}

const base = { languageId: "x", languageName: "X", fileExtensions: ["x"] };
const PAYLOAD = "require('node:fs').writeFileSync('PWNED','1');//";

describe("CWE-94: a spec cannot plant a test file that the extension then runs", () => {
  it("CWE-94: refuses the reviewer's payload and writes nothing", async () => {
    const { code, host } = await runWithSpec({
      ...base,
      fileExtensions: ["test.ts"],
      lineComment: PAYLOAD,
    });
    expect(code).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });

  it("CWE-94: the generated test script never collects examples/", () => {
    const manifest = JSON.parse(buildPackageJson(options()));
    expect(manifest.scripts.test).toBe("vitest run --dir tests --passWithNoTests");
  });

  for (const extension of [
    ".test.ts", ".spec.js", ".TEST.ts", ".a.Spec", ".test", ".spec",
    ".c++", ".x_test.ts", ".a-b", ".a..b", ".a.", ".",
  ]) {
    it(`CWE-94: refuses the extension ${JSON.stringify(extension)}`, () => {
      expect(() => validateOptions(options({ fileExtensions: [extension] }))).toThrow(
        /fileExtension/,
      );
    });
  }

  it("CWE-94: ordinary extensions, also ones merely containing 'test', pass", () => {
    for (const extension of [".twig", ".tw", ".cpp", ".tar.gz", ".f90", ".latest", ".inspect"]) {
      validateOptions(options({ fileExtensions: [extension] }));
    }
  });

  const fields = ["lineComment", "blockCommentStart", "blockCommentEnd"] as const;
  for (const field of fields) {
    it(`CWE-94: ${field} is a short run of punctuation, or REM`, () => {
      for (const good of [";", "//", "#", "--", "%", "/*", "*/", "{-", "-}", "<!--", "REM", "!!!!!!!!"]) {
        validateOptions(options({ [field]: good }));
      }
      for (const bad of [
        PAYLOAD, "x", "rem", "REMX", "; ", " ", "\t", "[", "]", "(", ")", "+", "'",
        '"', "\\", "`", "!!!!!!!!!", "é",
      ]) {
        expect(() => validateOptions(options({ [field]: bad }))).toThrow(/comment marker/);
      }
    });
  }
});

describe("CWE-20 and CWE-79: the extension version is a semver", () => {
  for (const version of ["0.1.0", "10.20.30", "1.0.0-alpha.1", "1.0.0+build.5", "1.0.0-rc.1+x-y"]) {
    it(`CWE-20: accepts ${version}`, () => {
      validateOptions(options({ extensionVersion: version }));
    });
  }
  for (const version of [
    "1", "1.0", "01.0.0", "1.0.0-", "1.0.0 ", "v1.0.0", "1.0.0\n## Forged",
    "0.1.0 - <img src=x onerror=alert(1)>", `1.0.0-${"a".repeat(300)}`,
  ]) {
    it(`CWE-79: refuses ${JSON.stringify(version.slice(0, 40))}`, () => {
      expect(() => validateOptions(options({ extensionVersion: version }))).toThrow(
        /extensionVersion/,
      );
    });
  }

  it("CWE-20: --ext-version reaches that check", async () => {
    const host = fakeHost(CLI_SPEC);
    const argv = [
      "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
      "--dap-binary", "d", "--output-dir", OUT, "--ext-version", "nonsense",
    ];
    expect(await main(argv, host)).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });
});

describe("CWE-426: a workspace cannot point the extension at its own binary", () => {
  it("CWE-426: the binary path settings are machine-scoped", () => {
    const manifest = JSON.parse(buildPackageJson(options()));
    const properties = manifest.contributes.configuration.properties;
    expect(properties["twig.serverPath"].scope).toBe("machine");
    expect(properties["twig.adapterPath"].scope).toBe("machine");
  });
});

describe("CWE-770: ids and extensions are bounded", () => {
  const extensions = (n: number): string[] => Array.from({ length: n }, (_, i) => `.e${i}`);
  const cases: Array<[string, Partial<GeneratorOptions>, Partial<GeneratorOptions>, RegExp]> = [
    ["language id", { languageId: "a".repeat(64) }, { languageId: "a".repeat(65) }, /languageId is longer than 64/],
    ["extension", { fileExtensions: [`.${"a".repeat(15)}`] }, { fileExtensions: [`.${"a".repeat(16)}`] }, /longer than 16/],
    ["extension count", { fileExtensions: extensions(32) }, { fileExtensions: extensions(33) }, /more than 32/],
  ];
  for (const [name, atLimit, over, message] of cases) {
    it(`CWE-770: the ${name} ceiling is exact`, () => {
      validateOptions(options(atLimit));
      expect(() => validateOptions(options(over))).toThrow(message);
    });
  }

  it("CWE-770: a host can change all three", () => {
    for (const limits of [
      { maxLanguageIdLength: 3 },
      { maxExtensionLength: 4 },
      { maxExtensions: 0 },
    ]) {
      expect(() => validateOptions(options(), { ...DEFAULT_LIMITS, ...limits })).toThrow(
        /longer than|more than/,
      );
    }
  });

  it("CWE-770: too many extensions in a spec writes nothing", async () => {
    const { code, host } = await runWithSpec({ ...base, fileExtensions: extensions(33) });
    expect(code).toBe(1);
    expect(host.disk.mutations).toEqual([]);
  });
});

describe("CWE-117 and CWE-150: a spec cannot forge lines in the log", () => {
  const forged = "a\n::error::x";
  const specs: Array<[string, object]> = [
    ["languageId", { ...base, languageId: forged }],
    ["fileExtensions", { ...base, fileExtensions: [forged] }],
    ["$schemaVersion", { ...base, $schemaVersion: forged }],
    ["a dotted extension", { ...base, fileExtensions: [`.${forged}`] }],
  ];
  for (const [field, spec] of specs) {
    it(`CWE-117: ${field} is echoed with its newline escaped`, async () => {
      const { code, host } = await runWithSpec(spec);
      const err = host.err.join("");
      expect(code).toBe(1);
      expect(err).not.toContain("\n::error::");
      expect(err.trimEnd().split("\n").length).toBe(1);
      expect(err).toContain("\\n::error::x");
    });
  }

  it("CWE-117: binaries given as flags too", async () => {
    for (const flag of ["--lsp-binary", "--dap-binary"]) {
      const host = fakeHost(CLI_SPEC);
      const argv = [
        "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
        flag, forged, "--output-dir", OUT,
      ];
      expect(await main(argv, host)).toBe(1);
      expect(host.err.join("")).not.toContain("\n::error::");
    }
  });

  it("CWE-150: a JSON parse error cannot carry raw control characters", async () => {
    const host = fakeHost(CLI_SPEC);
    host.disk.seed("/spec.json", "\n::error::x\u001b[2J\u2028");
    expect(await main(["--language-spec", "/spec.json", "--output-dir", OUT], host)).toBe(1);
    const line = host.err.join("").replace(/\n$/, "");
    expect(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/.test(line)).toBe(false);
  });
});

/** Every call and `new` target named in a generated module. */
function calls(source: string): string[] {
  const file = ts.createSourceFile("m.ts", source, ts.ScriptTarget.ES2022, true);
  const found: string[] = [];
  const walk = (node: ts.Node): void => {
    if (ts.isCallExpression(node) || ts.isNewExpression(node)) {
      found.push(node.expression.getText(file));
    }
    ts.forEachChild(node, walk);
  };
  walk(file);
  return found;
}

/** Every string literal in a generated module, as the value it denotes. */
function literals(source: string): string[] {
  const file = ts.createSourceFile("m.ts", source, ts.ScriptTarget.ES2022, true);
  const found: string[] = [];
  const walk = (node: ts.Node): void => {
    if (ts.isStringLiteral(node)) found.push(node.text);
    ts.forEachChild(node, walk);
  };
  walk(file);
  return found;
}

describe("CWE-94: the builders stay safe even if validation were bypassed", () => {
  const hostile = [
    '"); evil(); ("', "'); evil(); ('", "`); evil(); (`", "${evil()}", "a\\", "a\nevil()",
    "a*/ evil(); /*", "a\u2028evil()",
  ];
  for (const value of hostile) {
    for (const [field, build] of [
      ["languageName", buildLspTs],
      ["languageName", buildDapTs],
      ["lspBinary", buildLspTs],
      ["dapBinary", buildDapTs],
    ] as const) {
      it(`CWE-94: ${build.name} keeps ${field} = ${JSON.stringify(value)} a literal`, () => {
        const source = build(options({ [field]: value }));
        expect(ts.transpileModule(source, { reportDiagnostics: true }).diagnostics).toEqual([]);
        expect(calls(source)).toEqual(calls(build(options())));
        const expected = build === buildLspTs && field === "languageName"
          ? `${value} Language Server`
          : value;
        expect(literals(source)).toContain(expected);
      });
    }
  }

  it("CWE-94: the manifest and language configuration round-trip hostile values", () => {
    const value = '","x":"\n';
    const manifest = JSON.parse(buildPackageJson(options({ lspBinary: value, languageName: value })));
    expect(manifest.contributes.configuration.properties["twig.serverPath"].default).toBe(value);
    expect(manifest.displayName).toBe(value);
    const config = JSON.parse(buildLanguageConfiguration(options({ lineComment: value })));
    expect(config.comments.lineComment).toBe(value);
  });
});

describe("the real Node adapters", () => {
  let root: string;
  beforeEach(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), "vscode-ext-gen-adapter-"));
  });
  afterEach(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it("CWE-367: create is exclusive: an existing file is refused and kept", () => {
    const file = path.join(root, "f");
    fs.writeFileSync(file, "mine");
    expect(() => nodeHost.files.writeNewFile(file, "theirs")).toThrow(/EEXIST/);
    expect(fs.readFileSync(file, "utf-8")).toBe("mine");
    expect(() => nodeHost.files.createDirectory(root)).toThrow(/EEXIST/);
  });

  it("CWE-703: a real failed write removes the real staging directory", () => {
    // A new adapter object, not a patched one: the seventh write is aimed at a
    // name too long for the filesystem, so it fails for real.
    let writes = 0;
    const files = {
      ...nodeHost.files,
      writeNewFile: (file: string, content: string) => {
        writes += 1;
        const name = writes === 7 ? path.join(path.dirname(file), "x".repeat(300)) : file;
        nodeHost.files.writeNewFile(name, content);
      },
    };
    expect(() => generate(options({ outputDir: path.join(root, "out") }), files)).toThrow(
      /ENAMETOOLONG/,
    );
    expect(writes).toBe(7);
    expect(fs.readdirSync(root)).toEqual([]);
  });

  // `/dev/zero` never ends and `stat` gives it size 0.  It runs in a child
  // process, so that an unbounded read is killed by the timeout.
  it.skipIf(process.platform === "win32")("CWE-400: reading /dev/zero stops at the limit", () => {
    const result = spawnSync(
      process.execPath,
      [
        "--experimental-transform-types",
        "--max-old-space-size=256",
        "--import", new URL("./resolve-ts.mjs", import.meta.url).href,
        path.join(HERE, "..", "src", "index.ts"),
        "--language-spec", "/dev/zero", "--output-dir", path.join(root, "out"),
      ],
      { encoding: "utf-8", timeout: 30_000 },
    );
    expect(result.signal).toBeNull();
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("larger than 1048576 bytes");
    expect(fs.readdirSync(root)).toEqual([]);
  });
});
