/**
 * quote.test.ts -- the forms in which a name may be shown (#23067).
 *
 * The expected words are GNU coreutils 9.4's, in a UTF-8 locale, except that
 * the bidirectional controls are escaped here and left alone there.
 */

import { describe, expect, it } from "vitest";
import {
  cEscape,
  cQuote,
  failure,
  printable,
  printableLines,
  questionMarks,
  quoteaf,
  quotef,
  quotefBytes,
  reason,
  shellName,
} from "../src/quote.js";

const ESC = "\x1b";
const CSI = "\x9b";
const RLO = "\u202e";
/** Every character that must never reach a terminal as it is. */
const UNSAFE = [
  ...Array.from({ length: 32 }, (_, i) => String.fromCharCode(i)),
  ...Array.from({ length: 33 }, (_, i) => String.fromCharCode(0x7f + i)),
  "\u061c", "\u200e", "\u200f", "\u2028", "\u2029",
  "\u202a", "\u202b", "\u202c", "\u202d", "\u202e",
  "\u2066", "\u2067", "\u2068", "\u2069",
];

describe("names in messages", () => {
  // name, quotef, quoteaf
  it.each<[string, string, string]>([
    ["plain", "plain", "'plain'"],
    ["é", "é", "'é'"],
    ["a b", "'a b'", "'a b'"],
    ["a:b", "'a:b'", "'a:b'"],
    ["a'b", `"a'b"`, `"a'b"`],
    ["a'$b", "'a'\\''$b'", "'a'\\''$b'"],
    ["a'!b", "'a'\\''!b'", "'a'\\''!b'"],
    ["a!b", "'a!b'", "'a!b'"],
    ['a"b', `'a"b'`, `'a"b'`],
    ["a\\b", "'a\\b'", "'a\\b'"],
    ["#a", "'#a'", "'#a'"],
    ["a#", "a#", "'a#'"],
    ["~", "'~'", "'~'"],
    ["a~", "a~", "'a~'"],
    ["{", "'{'", "'{'"],
    ["a{}", "a{}", "'a{}'"],
    ["", "''", "''"],
    [`a${ESC}b`, "'a'$'\\033''b'", "'a'$'\\033''b'"],
    ["a\x07", "'a'$'\\a'", "'a'$'\\a'"],
    ["\nb", "''$'\\n''b'", "''$'\\n''b'"],
    [`${ESC}${ESC}`, "''$'\\033\\033'", "''$'\\033\\033'"],
    [`a'${ESC}`, "'a'\\'''$'\\033'", "'a'\\'''$'\\033'"],
    [`a${CSI}b`, "'a'$'\\302\\233''b'", "'a'$'\\302\\233''b'"],
    [`a${RLO}b`, "'a'$'\\342\\200\\256''b'", "'a'$'\\342\\200\\256''b'"],
    ["\x7f", "''$'\\177'", "''$'\\177'"],
  ])("%j", (name, bare, always) => {
    expect([quotef(name), quoteaf(name)]).toEqual([bare, always]);
  });

  // An interactive shell expands `!` inside double quotes.
  it.each(["'!", "!'", "a'!!", `'!${ESC}`])("never puts %j in double quotes", (name) => {
    const forms = [quotef(name), quoteaf(name), shellName(name), quotefBytes(Buffer.from(name))];
    for (const form of forms) expect(form.startsWith("'"), form).toBe(true);
  });

  it("needs no quotes for a colon in a listing", () => {
    expect([shellName("a:b"), shellName("a b")]).toEqual(["a:b", "'a b'"]);
  });

  it("escapes each byte of a name that is not UTF-8", () => {
    expect(quotefBytes(Buffer.from([0x61, 0xe9, 0x0a, 0x1b]))).toBe("'a'$'\\351\\n\\033'");
  });

  it.each(UNSAFE)("lets %j through in no form", (c) => {
    const name = `a${c}b`;
    const forms = [quotef, quoteaf, shellName, cEscape, cQuote, printable, questionMarks];
    for (const form of forms) expect(form(name), form.name).not.toContain(c);
  });
});

describe("other forms", () => {
  it("printable names each character by its number", () => {
    expect(printable(`${ESC}\n\t${CSI}${RLO}é`)).toBe("\\x1b\\x0a\\x09\\x9b\\u{202e}é");
  });

  it("printableLines lets lines and tabs stand", () => {
    expect(printableLines(`a\tb\n${ESC}\r`)).toBe("a\tb\n\\x1b\\x0d");
  });

  it("cEscape is tar's", () => {
    expect(cEscape(`a${ESC}\n\\ 'é${CSI}`)).toBe("a\\033\\n\\\\ 'é\\302\\233");
  });

  it("cQuote is diff's, and leaves a plain name alone", () => {
    expect([cQuote("a'$b"), cQuote("a b"), cQuote('a"\\'), cQuote("é\t")]).toEqual([
      "a'$b",
      '"a b"',
      '"a\\"\\\\"',
      '"\\303\\251\\t"',
    ]);
  });
});

/** A system error as Node throws it. */
const system = (code: string, path?: string, syscall = "open") =>
  Object.assign(new Error(`${code}: odd words, ${syscall} '${path}'`), { code, path, syscall });

describe("errors", () => {
  it.each([
    ["EISDIR", "Is a directory"],
    ["EACCES", "Permission denied"],
    ["ENOENT", "No such file or directory"],
    ["ENOTDIR", "Not a directory"],
    ["EWHAT", "odd words"],
  ])("%s reads %s", (code, words) => {
    expect(reason(system(code, `/a${ESC}`))).toBe(words);
  });

  it("escapes the words of anything else", () => {
    expect(reason(new Error(`EODD: ${ESC}`))).toBe("EODD: \\x1b");
    expect(reason(`${ESC}`)).toBe("\\x1b");
    expect(failure(null)).toBe("null");
    expect(reason({})).toBe("[object Object]");
  });

  it("failure says which path, quoted", () => {
    expect(failure(system("ENOENT", `a${ESC}`))).toBe("'a'$'\\033': No such file or directory");
    expect(failure(system("EPIPE", undefined, "write"))).toBe("Broken pipe");
    expect(failure(new Error(`'x' is not\n${ESC}`))).toBe("'x' is not\n\\x1b");
  });
});
