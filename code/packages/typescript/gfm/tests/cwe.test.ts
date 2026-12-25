/**
 * Hostile Markdown, by CWE class.
 *
 * This package joins a parser to an HTML renderer, so what matters is what an
 * author of untrusted Markdown can get into the page, and whether ordinary-sized
 * hostile documents are handled. Very deep block nesting and repeated unclosed
 * link openers are NOT covered here: the parser does not yet withstand them
 * (see the CHANGELOG).
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { parse, toHtml } from "../src/index.js";

const render = (markdown: string) => toHtml(parse(markdown));
const safe = (markdown: string) => toHtml(parse(markdown), { sanitize: true });

describe("CWE-79: script cannot ride in on a URL", () => {
  for (const url of [
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "&#106;avascript:alert(1)",
    "vbscript:msgbox(1)",
    "data:text/html,x",
    "blob:x",
  ]) {
    it(`CWE-79: empties a link and an image pointing at ${url}`, () => {
      expect(render(`[a](${url})`)).toBe('<p><a href="">a</a></p>\n');
      expect(render(`![b](${url})`)).toBe('<p><img src="" alt="b" /></p>\n');
    });
  }

  it("CWE-79: empties a javascript autolink", () => {
    expect(render("<javascript:alert(1)>")).toContain('href=""');
  });

  it("CWE-79: a quote in a URL or title cannot leave the attribute", () => {
    const html = render(`[a](x"onmouseover="alert(1) "t\\"><script>")`);
    expect(html).not.toContain("<script>");
    expect(html).not.toContain('"onmouseover="');
  });

  it("CWE-79: sanitize drops raw HTML, block and inline", () => {
    const markdown = "<script>alert(1)</script>\n\nhi <img src=x onerror=alert(1)>\n";
    // Raw HTML passes through by default, as CommonMark requires.
    expect(render(markdown)).toContain("<script>");
    expect(safe(markdown)).not.toContain("<script>");
    expect(safe(markdown)).not.toContain("onerror");
  });
});

describe("CWE-400 and CWE-1333: long hostile runs finish", () => {
  const n = 5_000;
  for (const [name, markdown] of [
    ["unmatched emphasis", "*a **".repeat(n)],
    ["unmatched backticks", "a``".repeat(n)],
    ["unclosed tags", "<a ".repeat(n)],
    ["unmatched strikethrough", "~~a ".repeat(n)],
    ["a huge run of spaces", `a${" ".repeat(100_000)}b`],
    ["a long would-be URL", `www.${"a.".repeat(n)}`],
    ["a long would-be email", "a@".repeat(n)],
    ["a very wide table", `|${"a|".repeat(n)}\n|${"-|".repeat(n)}\n`],
  ] as const) {
    it(`CWE-400: renders ${name}`, () => {
      expect(render(markdown).length).toBeGreaterThan(0);
    });
  }
});

describe("CWE-20: numeric character references", () => {
  it("CWE-20: replaces NUL and leaves an out-of-range reference as text", () => {
    expect(render("&#99999999999;&#0;")).toBe("<p>&amp;#99999999999;\ufffd</p>\n");
  });
});
