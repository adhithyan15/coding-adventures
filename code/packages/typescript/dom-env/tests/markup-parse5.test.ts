/**
 * # Does a browser read it the same way? (CWE-79, CWE-116)
 *
 * `parse5` implements the HTML standard's parser, so it is the oracle here,
 * and only here: a development dependency the library never imports. For
 * every string dom-env accepts, parse5 must read both that string and
 * dom-env's serialization of it as the same tree dom-env holds. Generated
 * strings are evidence, not a proof.
 */
import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { defaultTreeAdapter, html, parse, parseFragment } from "parse5";
import { SVG_NAMESPACE } from "../src/index.js";
import { ACCEPTED, build, type Context } from "./markup-cases.js";

/** One node, reduced to what both sides can report. */
type Shape = [string, string] | [string, string, [string, string][], Shape[]];

const space = (namespace: string): string => (namespace === SVG_NAMESPACE ? "svg" : "html");

/** Join adjacent text, so that two ways of splitting it compare equal. */
function joined(shapes: Shape[]): Shape[] {
  const found: Shape[] = [];
  for (const shape of shapes) {
    const last = found[found.length - 1];
    if (shape[0] === "#text" && last?.[0] === "#text") last[1] += shape[1] as string;
    else found.push(shape);
  }
  return found;
}

function ours(node: any): Shape[] {
  return joined(
    [...node.childNodes].map((child: any): Shape => {
      if (child.nodeType === 3) return ["#text", child.data];
      if (child.nodeType === 8) return ["#comment", child.data];
      const attributes = [...child.attributes].map((a: any): [string, string] => [a.name, a.value]);
      return [space(child.namespaceURI), child.localName, attributes, ours(child)];
    }),
  );
}

function theirs(node: any): Shape[] {
  return joined(
    (node.childNodes as any[]).map((child): Shape => {
      if (child.nodeName === "#text") return ["#text", child.value];
      if (child.nodeName === "#comment") return ["#comment", child.data];
      const attributes = child.attrs.map((a: any): [string, string] => [a.prefix ? `${a.prefix}:${a.name}` : a.name, a.value]);
      return [space(child.namespaceURI), child.tagName, attributes, theirs(child)];
    }),
  );
}

/**
 * Set `markup` on the last element of `context`. `null` if dom-env refused
 * it; otherwise what each side reads.
 */
function compare(context: Context, markup: string): { ours: string; read: string; again: string; document: string } | null {
  const built = build(context, markup);
  if (built === null) return null;
  const { window, target, svg } = built;
  const last = context[context.length - 1] ?? "body";
  const element = defaultTreeAdapter.createElement(last, (svg ? html.NS.SVG : html.NS.HTML) as never, []);
  const fragment = (text: string): string => JSON.stringify(theirs((parseFragment as any)(element, text)));
  const expected = JSON.stringify(ours(target));
  // The whole page, read as a document: the content rules apply all the way.
  const page: any = parse(`<!DOCTYPE html><body>${window.document.body.innerHTML}</body>`);
  let at = page.childNodes[1].childNodes[1];
  for (let i = 0; i < context.length; i++) at = at?.childNodes[0];
  // A `pre` or `textarea` whose text begins with a newline loses it when it is
  // written out and read as a whole page. A browser's own `innerHTML` does the
  // same; no element can come of it.
  const loses = (last === "pre" || last === "textarea") && target.textContent.startsWith("\n");
  return {
    ours: expected,
    read: fragment(markup),
    again: fragment(target.innerHTML),
    document: at === undefined ? "" : loses ? expected : JSON.stringify(theirs(at)),
  };
}

/** `true` if refused, or if every reading agrees. */
function agrees(context: Context, markup: string): boolean {
  const seen = compare(context, markup);
  return seen === null || (seen.read === seen.ours && seen.again === seen.ours && seen.document === seen.ours);
}

const CONTEXTS: readonly Context[] = [
  ["div"], ["span"], ["p"], ["a"], ["li"], ["form"], ["button"], ["h1"], ["pre"],
  ["ul"], ["dl"], ["select"], ["select", "optgroup"], ["select", "option"],
  ["table"], ["table", "tbody"], ["table", "tbody", "tr"], ["table", "tbody", "tr", "td"], ["table", "colgroup"],
  ["svg"], ["svg", "g"], ["svg", "a"], ["svg", "filter"], ["svg", "title"], ["svg", "desc"], ["form", "div"], ["p", "span"], ["ul", "li", "div"],
];

describe("parse5 reads what is beside each rule as dom-env does", () => {
  it("and reads the markup, what is written out, and the whole page alike", () => {
    for (const [context, markup] of ACCEPTED) {
      const seen = compare(context, markup)!;
      expect([markup, seen.read, seen.again, seen.document]).toEqual([markup, seen.ours, seen.ours, seen.ours]);
    }
  });

  it("the oracle sees a difference where there is one (negative control)", () => {
    const element = defaultTreeAdapter.createElement("div", html.NS.HTML as never, []);
    expect(theirs((parseFragment as any)(element, "<p><div></div></p>")).length).toBe(3);
    expect(theirs((parseFragment as any)(element, "<svg><b></b></svg>")).length).toBe(2);
  });
});

/** Pieces of markup, weighted towards the shapes that differ. */
const NAMES = [
  "a", "b", "p", "div", "span", "ul", "li", "dl", "dt", "dd", "h1", "h2", "form", "button", "input", "br", "img", "hr",
  "pre", "textarea", "select", "option", "optgroup", "table", "caption", "colgroup", "col", "thead", "tbody", "tr",
  "td", "th", "label", "em", "svg", "g", "path", "title", "desc", "defs", "use", "linearGradient", "stop", "clipPath",
  "text", "tspan", "marker", "pattern", "filter", "feGaussianBlur", "feMergeNode", "feblend", "feImage", "foreignObject", "script", "style", "math", "image", "A", "DIV", "SVG", "Path",
];
const ATTRIBUTES = [
  "id='i'", "class=\"c d\"", "href='/x?a=1&amp;b'", "href='#f'", "src='a.png'", "data-x='&lt;&quot;&gt;'", "value='v'",
  "selected", "checked", "type='radio'", "form='f'", "viewBox='0 0 1 1'", "d='M0'", "xmlns='http://www.w3.org/2000/svg'",
  "title='</p>'", "aria-label='&#x41;'", "onx='1'", "data-X='1'", "href='javascript:1'", "CLASS='z'",
];
const TEXTS = [
  "x", " ", "\n", "&amp;", "&lt;/textarea&gt;", "&nbsp;", "<!--c-->", "<!--<img>-->", "é", "\r\n", "]]>", "-->", ">",
  // Rarely accepted, so listed once among the others.
  "</p>", "<", "&#10;",
];

/** Turn bytes into markup that is mostly well formed. */
function generate(bytes: Uint8Array): string {
  let at = 0;
  const next = (n: number): number => (bytes[at++] ?? 0) % n;
  const open: string[] = [];
  let out = "";
  while (at < bytes.length) {
    const kind = next(8);
    if (kind < 3) {
      const name = NAMES[next(NAMES.length)];
      const attribute = next(3) === 0 ? ` ${ATTRIBUTES[next(ATTRIBUTES.length)]}` : "";
      out += `<${name}${attribute}${next(12) === 0 ? "/" : ""}>`;
      if (!["br", "img", "hr", "input", "col"].includes(name) && !out.endsWith("/>")) open.push(name);
    } else if (kind < 5 && open.length > 0) out += `</${open.pop()}>`;
    else out += TEXTS[next(TEXTS.length)];
  }
  while (open.length > 0) out += `</${open.pop()}>`;
  return out;
}

describe("differential: parse5 reads what dom-env accepts as dom-env does", () => {
  it("on generated markup in many contexts", () => {
    let accepted = 0;
    let failure = "";
    assertProperty(
      Gen.bytes(2, 24),
      (bytes) => {
        const context = CONTEXTS[bytes[0] % CONTEXTS.length];
        const markup = generate(bytes.subarray(1));
        const seen = compare(context, markup);
        if (seen === null) return true;
        if (seen.ours.includes('"html"') || seen.ours.includes('"svg"')) accepted++;
        const same = agrees(context, markup);
        if (!same) failure = JSON.stringify(seen) + " " + `${context.join(">")} ${JSON.stringify(markup)}`;
        return same;
      },
      { numTests: 40_000, seed: 0x9a75e5n },
    );
    expect(failure).toBe("");
    expect([accepted > 1000, accepted]).toEqual([true, accepted]); // elements were compared, not only text
  });
});
