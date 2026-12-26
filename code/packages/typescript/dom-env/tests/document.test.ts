// BR05 §4, the "Document and node identity" and "Namespaces" rows; §2.1, §6.3.
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  createDomEnvironment,
  DomError,
  DomNotImplementedError,
  HTML_NAMESPACE,
  SVG_NAMESPACE,
} from "../src/index.js";
import * as api from "../src/index.js";
import type { HTMLIFrameElement } from "../src/index.js";
import { env, outline } from "./support.js";

describe("the environment", () => {
  it("returns a frozen record and a document with a head and a body", () => {
    const window = {};
    const made = createDomEnvironment({ window });
    expect(Object.isFrozen(made)).toBe(true);
    const { document } = made;
    expect(document.defaultView).toBe(window);
    expect(Object.keys(window)).toEqual([]);
    expect(document.nodeType).toBe(9);
    expect(document.nodeName).toBe("#document");
    expect(document.ownerDocument).toBeNull();
    expect(document.nodeValue).toBeNull();
    expect(document.isConnected).toBe(true);
    expect(outline(document.documentElement!)).toBe("<HTML><HEAD></HEAD><BODY></BODY></HTML>");
    expect(document.firstElementChild).toBe(document.documentElement);
    expect(document.head!.tagName).toBe("HEAD");
    expect(document.body!.tagName).toBe("BODY");
  });

  it("looks for head and body among elements only", () => {
    const { document } = env();
    const html = document.documentElement!;
    html.insertBefore(document.createTextNode("body"), html.firstChild);
    expect(document.head!.tagName).toBe("HEAD");
    html.textContent = "";
    expect(document.body).toBeNull();
  });

  it("gives each environment its own document over the same classes", () => {
    const a = env();
    const b = env();
    expect(a.document === b.document).toBe(false);
    expect(a.Element).toBe(b.Element);
  });

  it("freezes everything the module exports", () => {
    expect(Object.keys(api).length).toBeGreaterThan(8);
    for (const value of Object.values(api)) {
      expect(Object.isFrozen(value)).toBe(true);
      if (typeof value === "function") expect(Object.isFrozen(value.prototype)).toBe(true);
    }
  });

  it("requires an injected window", () => {
    for (const bad of [undefined, null, {}, { window: null }, { window: 1 }, Object.create({ window: {} })]) {
      expect(() => createDomEnvironment(bad as { window: object })).toThrow(TypeError);
    }
  });
});

describe("elements", () => {
  it("lower-cases HTML names and upper-cases tagName", () => {
    const { document, HTMLElement, Element, Node, EventTarget } = env();
    const div = document.createElement("DiV");
    expect([div.localName, div.tagName, div.nodeName, div.nodeType]).toEqual(["div", "DIV", "DIV", 1]);
    expect(div.namespaceURI).toBe(HTML_NAMESPACE);
    expect(div.ownerDocument).toBe(document);
    expect(document.createTextNode("x").ownerDocument).toBe(document);
    expect(document.createTextNode("x").nodeName).toBe("#text");
    for (const Class of [HTMLElement, Element, Node, EventTarget]) expect(div instanceof Class).toBe(true);
  });

  it("keeps case for SVG, and takes an HTML name as given through createElementNS", () => {
    const { document, SVGElement, HTMLElement } = env();
    const box = document.createElementNS(SVG_NAMESPACE, "foreignObject");
    expect([box.localName, box.tagName, box.nodeName]).toEqual(["foreignObject", "foreignObject", "foreignObject"]);
    expect(box.namespaceURI).toBe(SVG_NAMESPACE);
    expect(box instanceof SVGElement).toBe(true);
    expect(box instanceof HTMLElement).toBe(false);
    expect(document.createElementNS(SVG_NAMESPACE, "a") instanceof SVGElement).toBe(true);
    const custom = document.createElementNS(HTML_NAMESPACE, "Div");
    expect([custom.localName, custom.tagName]).toEqual(["Div", "DIV"]);
  });

  it("refuses every other namespace (CWE-20)", () => {
    const { document } = env();
    for (const namespace of [null, "", "http://www.w3.org/1998/Math/MathML", "HTTP://WWW.W3.ORG/1999/XHTML", "__proto__"]) {
      expect(() => document.createElementNS(namespace, "a")).toThrow(DomError);
    }
    expect(() => document.createElementNS(SVG_NAMESPACE, "svg:rect")).toThrow(DomError);
  });

  it("gives each listed tag its own class", () => {
    const made = env();
    const table = [
      ["a", made.HTMLAnchorElement],
      ["button", made.HTMLButtonElement],
      ["canvas", made.HTMLCanvasElement],
      ["form", made.HTMLFormElement],
      ["iframe", made.HTMLIFrameElement],
      ["input", made.HTMLInputElement],
      ["label", made.HTMLLabelElement],
      ["option", made.HTMLOptionElement],
      ["select", made.HTMLSelectElement],
      ["style", made.HTMLStyleElement],
      ["textarea", made.HTMLTextAreaElement],
      ["div", made.HTMLElement],
    ] as const;
    for (const [tag, Class] of table) {
      expect(Object.getPrototypeOf(made.document.createElement(tag))).toBe(Class.prototype);
    }
  });

  it("an iframe has no browsing context", () => {
    const { document } = env();
    const frame = document.createElement("iframe") as HTMLIFrameElement;
    frame.setAttribute("src", "https://example.invalid/");
    expect(frame.contentDocument).toBeNull();
    expect(frame.contentWindow).toBeNull();
  });

  it("finds an element by id, first in document order", () => {
    const { document } = env();
    const outer = document.body!.appendChild(document.createElement("div"));
    const inner = outer.appendChild(document.createElement("span"));
    const later = document.body!.appendChild(document.createElement("p"));
    inner.id = "k";
    later.id = "k";
    outer.appendChild(document.createTextNode("k"));
    expect(document.getElementById("k")).toBe(inner);
    expect(document.getElementById("missing")).toBeNull();
    expect(document.getElementById("")).toBeNull();
    const detached = document.createElement("div");
    detached.id = "d";
    expect(document.getElementById("d")).toBeNull();
    for (const odd of ["__proto__", "constructor"]) expect(document.getElementById(odd)).toBeNull();
  });
});

describe("members of later slices", () => {
  it("throw for markup, so an assignment cannot silently do nothing (CWE-79)", () => {
    const { document } = env();
    const div = document.createElement("div");
    const markup = '<img src=x onerror="alert(1)">';
    expect(() => {
      div.innerHTML = markup;
    }).toThrow(DomNotImplementedError);
    expect(() => {
      div.outerHTML = markup;
    }).toThrow(DomNotImplementedError);
    expect(() => div.innerHTML).toThrow("innerHTML is not implemented in dom-env slice 2");
    expect(() => div.outerHTML).toThrow("outerHTML is not implemented in dom-env slice 2");
    expect(div.childNodes.length).toBe(0);
  });

  it("are otherwise absent", () => {
    const { document } = env();
    const input = document.createElement("input");
    for (const member of ["addEventListener", "dispatchEvent", "value", "style", "querySelector", "focus", "insertAdjacentHTML"]) {
      expect(member in input).toBe(false);
    }
    expect("cookie" in document).toBe(false);
    expect("write" in document).toBe(false);
  });
});
