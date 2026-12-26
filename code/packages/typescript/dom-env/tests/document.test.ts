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
  /** Read and write `member`; both must name the slice that owns it. */
  function refuses(node: object, member: string, slice: number): void {
    const bag = node as Record<string, unknown>;
    const message = `${member} is not implemented in dom-env slice ${slice}`;
    expect(() => bag[member]).toThrow(message);
    expect(() => {
      bag[member] = "x";
    }).toThrow(message);
    expect(() => {
      bag[member] = "x";
    }).toThrow(DomNotImplementedError);
    expect(Object.hasOwn(node, member)).toBe(false);
  }

  it("throw on read and on write, naming their slice", () => {
    const { document } = env();
    const make = (tag: string): object => document.createElement(tag);
    const control = ["value", "type", "name", "disabled", "form", "labels"];
    const table: [object, number, string[]][] = [
      [make("div"), 3, ["addEventListener", "removeEventListener", "dispatchEvent", "focus", "blur", "tabIndex"]],
      [make("div"), 3, ["onclick", "onchange", "oninput", "onkeydown", "onsubmit"]],
      [document.createElementNS(SVG_NAMESPACE, "rect"), 3, ["onclick", "focus"]],
      [document.createTextNode("t"), 3, ["addEventListener"]],
      [document, 3, ["activeElement", "onclick", "oninput", "onselectionchange", "addEventListener"]],
      [make("div"), 4, ["click"]],
      [make("input"), 4, [...control, "defaultValue", "checked", "defaultChecked", "multiple", "min", "max", "step"]],
      [make("textarea"), 4, [...control, "defaultValue"]],
      [make("select"), 4, [...control, "multiple", "options"]],
      [make("button"), 4, control],
      [make("option"), 4, ["value", "disabled", "form", "selected", "defaultSelected"]],
      [make("form"), 4, ["name", "reset"]],
      [make("div"), 5, ["matches", "closest", "querySelector", "querySelectorAll"]],
      [document, 5, ["querySelector", "querySelectorAll"]],
      [make("div"), 6, ["innerHTML", "outerHTML", "style", "hidden"]],
      [document.createElementNS(SVG_NAMESPACE, "svg"), 6, ["innerHTML", "style"]],
      [make("div"), 7, ["clientWidth"]],
      [make("canvas"), 7, ["getContext", "width", "height"]],
    ];
    for (const [node, slice, members] of table) for (const member of members) refuses(node, member, slice);
  });

  it("assigning input.value throws instead of storing a silent expando", () => {
    const input = env().document.createElement("input") as unknown as { value: string };
    expect(() => {
      input.value = "x";
    }).toThrow("value is not implemented in dom-env slice 4");
  });

  it("leaves React's expandos working on every kind of node", () => {
    const { document } = env();
    const nodes = [document, document.createTextNode("t"), document.createElement("input"), document.body!];
    for (const node of nodes) {
      const bag = node as unknown as Record<string, unknown>;
      const fiber = { tag: 5 };
      bag["__reactFiber$x"] = fiber;
      bag["__reactProps$x"] = { value: "v" };
      expect(bag["__reactFiber$x"]).toBe(fiber);
      expect((bag["__reactProps$x"] as { value: string }).value).toBe("v");
      expect(Object.isExtensible(node)).toBe(true);
    }
    // A name only a control owns is an ordinary expando elsewhere.
    const div = document.createElement("div") as unknown as { value: string };
    div.value = "mine";
    expect(div.value).toBe("mine");
  });

  it("leaves names no slice owns absent", () => {
    const { document } = env();
    const input = document.createElement("input");
    for (const member of ["insertAdjacentHTML", "cloneNode", "selectionStart"]) expect(member in input).toBe(false);
    expect("cookie" in document).toBe(false);
    expect("write" in document).toBe(false);
  });
});
