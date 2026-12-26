/**
 * # What a browser would read differently is refused (CWE-79, CWE-116)
 *
 * Markup that looks harmless to one parser and runs in another is mutation
 * XSS. These are the reproductions from review and the browser rules behind
 * them, written out by hand; `markup-parse5.test.ts` compares with a real
 * HTML parser.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { ACCEPTED, build, HOSTILE } from "./markup-cases.js";
import { env } from "./support.js";

describe("CWE-79 and CWE-116: what a browser would read differently is refused", () => {
  it("refuses each, changing nothing", () => {
    for (const [name, context, markup] of HOSTILE) expect([name, build(context, markup)]).toEqual([name, null]);
  });

  it("accepts what is beside each rule (negative controls)", () => {
    for (const [context, markup] of ACCEPTED) expect([markup, build(context, markup) !== null]).toEqual([markup, true]);
  });

  /** MEDIUM-1: these can write a `javascript:` URL into an attribute. */
  it("refuses SVG animation, in any case", () => {
    for (const name of ["animate", "set", "animateMotion", "animateTransform"]) {
      for (const written of [name, name.toLowerCase(), name.toUpperCase()]) {
        for (const context of [["div"], ["svg"]]) {
          const markup = context[0] === "svg" ? `<${written}/>` : `<svg><${written}/></svg>`;
          expect([written, build(context, markup)]).toEqual([written, null]);
        }
      }
    }
  });

  it("refuses HTML attributes and URLs that are not listed (with their controls)", () => {
    const taken = (markup: string): boolean => build(["div"], markup) !== null;
    for (const url of ["http://e/", "HTTPS://e/", "mailto:a@e", "tel:1", "/p", "p/q:r", "?a=b:c", "#f:g", "", ":x", "1a:b", "é:x"]) {
      expect([url, taken(`<a href="${url}">x</a>`)]).toEqual([url, true]);
    }
    for (const url of ["javascript:x", "data:,x", "vbscript:x", "file:///x", "blob:x", "ftp://e", "web+a:x", "a.b:c", "h t t p x:y", "&#x6A;ava&#9;script&#58;x"]) {
      for (const tag of [`<a href="${url}">x</a>`, `<img src="${url}">`, `<form action="${url}"></form>`, `<input formaction="${url}">`, `<q cite="${url}"></q>`]) {
        expect([tag, taken(tag)]).toEqual([tag, false]);
      }
    }
    for (const attribute of ["is='x'", "ping='/x'", "srcset='a 1x'", "background='/x'", "ONCLICK='1'", "data-='1'", "http-equiv='refresh'"]) {
      expect([attribute, taken(`<a ${attribute}></a>`)]).toEqual([attribute, false]);
    }
    expect(taken("<a DATA-X='1' ARIA-LABEL='x' CLASS='c'></a>")).toBe(true);
    expect(taken("<svg viewbox='0 0 1 1'></svg>")).toBe(false); // a browser would rename it
    expect(taken("<svg><lineargradient/></svg>")).toBe(false);
    expect([taken("<svg data-x='1'></svg>"), taken("<svg data-X='1'></svg>")]).toEqual([true, false]);
    expect(taken("<table><tbody><tr><td align='right'></td><th align='left'></th></tr></tbody></table>")).toBe(true);
    expect(taken("<p align='left'></p>")).toBe(false);
  });

  it("takes no markup into an HTML element named svg", () => {
    const window = env();
    const target = window.document.body!.appendChild(window.document.createElement("svg")) as any;
    expect(() => (target.innerHTML = "<p>x</p>")).toThrow("markup");
    expect(target.childNodes.length).toBe(0);
    target.innerHTML = "";
  });
});
