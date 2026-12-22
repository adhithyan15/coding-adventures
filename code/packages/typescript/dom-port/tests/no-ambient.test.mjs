// BR04 §3 rule 1 and CLAUDE.md rules 16-20: the package's own source never
// names an ambient DOM or host global, and never imports a host module.
//
// This test reads files, which the library itself never does: a test is an
// application boundary and may use node:fs.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const src = join(here, "..", "src");

const FORBIDDEN = [
  /\bdocument\s*\./,
  /\bwindow\b/,
  /\bglobalThis\b/,
  /\bcustomElements\b/,
  /\bHTMLElement\b/,
  /\bnavigator\b/,
  /\blocalStorage\b/,
  /\bfetch\s*\(/,
  /\bprocess\./,
  /\brequire\s*\(/,
  /from\s+["']node:/,
  /\beval\s*\(/,
  /\bnew\s+Function\b/,
];

/** Code only: drop comments, so documentation may still name `window`. */
function code(text) {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .split("\n")
    .map((line) => line.replace(/\/\/.*$/, ""))
    .join("\n");
}

function violations(text) {
  return FORBIDDEN.filter((pattern) => pattern.test(code(text))).map(String);
}

describe("no ambient authority in src/", () => {
  const files = readdirSync(src).filter((name) => name.endsWith(".ts"));

  it("finds the source files (the check is not vacuous)", () => {
    assert.ok(files.length >= 6, files.join(","));
  });

  for (const name of files) {
    it(`${name} names no ambient global or host module`, () => {
      assert.deepEqual(violations(readFileSync(join(src, name), "utf8")), []);
    });
  }

  it("negative control: the check catches each forbidden shape", () => {
    const samples = [
      "document.body.appendChild(x)",
      "window.mosaicHost",
      "globalThis.x = 1",
      "customElements.define('a-b', C)",
      "class C extends HTMLElement {}",
      "navigator.clipboard",
      "localStorage.getItem('k')",
      "fetch ('/x')",
      "process.env.X",
      "require('fs')",
      'import { readFileSync } from "node:fs";',
      "eval('1')",
      "new Function('return 1')",
    ];
    for (const sample of samples) assert.notDeepEqual(violations(sample), [], sample);
    assert.deepEqual(violations("// window is only mentioned in a comment"), []);
  });
});
