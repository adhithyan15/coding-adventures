// BR05 §4, the "Tree" row: links, moves, text, and live child lists.
import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { DomError } from "../src/index.js";
import type { Node } from "../src/index.js";
import { env, outline } from "./support.js";

function name(fn: () => unknown): string {
  try {
    fn();
  } catch (error) {
    return (error as Error).name;
  }
  return "nothing thrown";
}

describe("linking nodes", () => {
  it("appends, reads back and removes", () => {
    const { document } = env();
    const div = document.createElement("div");
    const a = document.createTextNode("a");
    const b = document.createElement("b");
    expect(div.firstChild).toBeNull();
    expect(div.lastChild).toBeNull();
    expect(div.appendChild(a)).toBe(a);
    div.appendChild(b);
    expect(div.firstChild).toBe(a);
    expect(div.lastChild).toBe(b);
    expect(a.parentNode).toBe(div);
    expect(a.parentElement).toBe(div);
    expect(div.firstElementChild).toBe(b);
    expect(outline(div)).toBe('<DIV>"a"<B></B></DIV>');
    expect(div.removeChild(a)).toBe(a);
    expect(a.parentNode).toBeNull();
    expect(a.parentElement).toBeNull();
    expect(outline(div)).toBe("<DIV><B></B></DIV>");
    div.removeChild(b);
    expect(div.firstElementChild).toBeNull();
  });

  it("inserts before a reference, at the end for null, and moves", () => {
    const { document } = env();
    const [p, q, x, y, z] = ["p", "q", "x", "y", "z"].map((tag) => document.createElement(tag));
    p.insertBefore(z, null);
    p.insertBefore(x, z);
    p.insertBefore(y, z);
    expect(outline(p)).toBe("<P><X></X><Y></Y><Z></Z></P>");
    p.insertBefore(z, x);
    expect(outline(p)).toBe("<P><Z></Z><X></X><Y></Y></P>");
    p.insertBefore(x, x); // before itself: stays
    expect(outline(p)).toBe("<P><Z></Z><X></X><Y></Y></P>");
    p.appendChild(z); // moving within a parent
    expect(outline(p)).toBe("<P><X></X><Y></Y><Z></Z></P>");
    q.appendChild(y); // moving between parents
    expect(outline(p)).toBe("<P><X></X><Z></Z></P>");
    expect(outline(q)).toBe("<Q><Y></Y></Q>");
    expect(p.lastChild).toBe(z);
  });

  it("finds ancestors, roots and connectedness", () => {
    const { document } = env();
    const div = document.createElement("div");
    const span = document.createElement("span");
    div.appendChild(span);
    expect(span.getRootNode()).toBe(div);
    expect(span.isConnected).toBe(false);
    expect(div.contains(span)).toBe(true);
    expect(div.contains(div)).toBe(true);
    expect(span.contains(div)).toBe(false);
    expect(div.contains(null)).toBe(false);
    expect(div.contains(undefined)).toBe(false);
    document.body!.appendChild(div);
    expect(span.isConnected).toBe(true);
    expect(span.getRootNode()).toBe(document);
    expect(document.contains(span)).toBe(true);
    expect(document.body!.parentElement).toBe(document.documentElement);
    expect(document.documentElement!.parentElement).toBeNull();
    expect(document.documentElement!.parentNode).toBe(document);
  });
});

describe("the live childNodes list", () => {
  it("is one object that follows every change", () => {
    const { document, Node } = env();
    const div = document.createElement("div");
    const list = div.childNodes;
    expect(list.length).toBe(0);
    expect(list.item(0)).toBeNull();
    expect(list[0]).toBeUndefined();
    const nodes = ["a", "b", "c", "d"].map((text) => div.appendChild(document.createTextNode(text)));
    expect(div.childNodes).toBe(list);
    expect(list.length).toBe(4);
    expect([list[0], list[1], list[2], list[3], list[4]]).toEqual([...nodes, undefined]);
    expect(list.item(2)).toBe(nodes[2]);
    expect([...list].length).toBe(4);
    expect(Array.from(list)[1]).toBe(nodes[1]);
    const seen: number[] = [];
    list.forEach((node, index, whole) => {
      expect(node instanceof Node).toBe(true);
      expect(whole).toBe(list);
      seen.push(index);
    });
    expect(seen).toEqual([0, 1, 2, 3]);
    expect(1 in list).toBe(true);
    expect(4 in list).toBe(false);
    expect("length" in list).toBe(true);
    div.removeChild(nodes[1]);
    expect(list[1]).toBe(nodes[2]);
    expect(list.length).toBe(3);
  });

  it("cannot be written to", () => {
    const { document } = env();
    const list = document.body!.childNodes as unknown as Record<string, unknown>;
    expect(() => {
      list[0] = 1;
    }).toThrow(TypeError);
    expect(() => {
      delete list[0];
    }).toThrow(TypeError);
    expect(() => Object.defineProperty(list, "x", { value: 1 })).toThrow(TypeError);
    expect(() => Object.freeze(list)).toThrow(TypeError);
    expect(() => Object.setPrototypeOf(list, null)).toThrow(TypeError);
  });
});

describe("siblings", () => {
  it("follow every insert, move and removal", () => {
    const { document } = env();
    const div = document.createElement("div");
    const [a, b, c] = ["a", "b", "c"].map((text) => div.appendChild(document.createTextNode(text)));
    expect([a.previousSibling, a.nextSibling, b.nextSibling, c.nextSibling]).toEqual([null, b, c, null]);
    expect(c.previousSibling).toBe(b);
    div.insertBefore(c, a);
    expect([c.previousSibling, c.nextSibling, a.previousSibling, b.nextSibling]).toEqual([null, a, c, null]);
    div.removeChild(a);
    expect([a.previousSibling, a.nextSibling, c.nextSibling, b.previousSibling]).toEqual([null, null, b, c]);
  });
});

describe("Text.data", () => {
  it("is the same string as nodeValue", () => {
    const { document } = env();
    const text = document.createTextNode("a");
    expect(text.data).toBe("a");
    text.data = "b";
    expect([text.data, text.nodeValue, text.textContent]).toEqual(["b", "b", "b"]);
    (text as { data: unknown }).data = 3;
    expect(text.data).toBe("3");
    (text as { data: unknown }).data = null;
    expect(text.data).toBe("");
    (text as { nodeValue: unknown }).nodeValue = undefined;
    expect(text.data).toBe("");
  });
});

describe("textContent and nodeValue", () => {
  it("reads every text below, in document order", () => {
    const { document } = env();
    const div = document.createElement("div");
    const b = document.createElement("b");
    div.appendChild(document.createTextNode("Hello, "));
    b.appendChild(document.createTextNode("world"));
    div.appendChild(b);
    div.appendChild(document.createTextNode("!"));
    expect(div.textContent).toBe("Hello, world!");
    expect(b.textContent).toBe("world");
    expect(document.createElement("p").textContent).toBe("");
    expect(document.textContent).toBeNull();
  });

  it("replaces all children with one text node, or none", () => {
    const { document } = env();
    const div = document.createElement("div");
    const old = div.appendChild(document.createElement("b"));
    div.textContent = "<i>not markup</i>";
    expect(old.parentNode).toBeNull();
    expect(div.childNodes.length).toBe(1);
    expect(div.firstChild!.nodeType).toBe(3);
    expect(div.textContent).toBe("<i>not markup</i>");
    (div as { textContent: unknown }).textContent = 42;
    expect(div.textContent).toBe("42");
    div.textContent = "";
    expect(div.childNodes.length).toBe(0);
    div.textContent = "x";
    div.textContent = null;
    expect(div.firstChild).toBeNull();
    (div as { textContent: unknown }).textContent = undefined;
    expect(div.firstChild).toBeNull();
    document.textContent = "ignored";
    expect(document.documentElement!.nodeName).toBe("HTML");
  });

  it("nodeValue is the data of a text node, and nothing for an element", () => {
    const { document, Text } = env();
    const text = document.createTextNode("a");
    expect(text instanceof Text).toBe(true);
    text.nodeValue = "b";
    expect(text.nodeValue).toBe("b");
    text.textContent = "c";
    expect(text.textContent).toBe("c");
    text.nodeValue = null;
    expect(text.nodeValue).toBe("");
    (text as { nodeValue: unknown }).nodeValue = 7;
    expect(text.nodeValue).toBe("7");
    const div = document.createElement("div");
    div.nodeValue = "ignored";
    expect(div.nodeValue).toBeNull();
    expect(div.childNodes.length).toBe(0);
  });
});

describe("hierarchy rules leave the tree as it was (CWE-20)", () => {
  it("refuses cycles, text parents, foreign nodes and bad references", () => {
    const first = env();
    const other = env();
    const { document } = first;
    const div = document.createElement("div");
    const span = div.appendChild(document.createElement("span"));
    const text = document.createTextNode("t");
    const stray = document.createElement("i");
    expect(name(() => div.appendChild(div))).toBe("HierarchyRequestError");
    expect(name(() => span.appendChild(div))).toBe("HierarchyRequestError");
    expect(name(() => text.appendChild(stray))).toBe("HierarchyRequestError");
    expect(name(() => div.appendChild(document))).toBe("HierarchyRequestError");
    expect(name(() => div.appendChild(other.document.createElement("b")))).toBe("WrongDocumentError");
    expect(name(() => div.removeChild(stray))).toBe("NotFoundError");
    expect(name(() => div.insertBefore(stray, text))).toBe("NotFoundError");
    for (const bad of [null, undefined, 1, "x", {}, Object.create(Object.getPrototypeOf(div))]) {
      expect(name(() => div.appendChild(bad as Node))).toBe("TypeError");
    }
    expect(name(() => div.removeChild(null as unknown as Node))).toBe("TypeError");
    expect(name(() => div.insertBefore(stray, {} as Node))).toBe("TypeError");
    expect(name(() => div.contains({} as Node))).toBe("TypeError");
    expect(outline(div)).toBe("<DIV><SPAN></SPAN></DIV>");
    expect(() => div.appendChild(div)).toThrow(DomError);
  });

  it("keeps the document to one element and no text", () => {
    const { document } = env();
    const html = document.documentElement!;
    expect(name(() => document.appendChild(document.createElement("div")))).toBe("HierarchyRequestError");
    expect(name(() => document.appendChild(document.createTextNode("x")))).toBe("HierarchyRequestError");
    document.appendChild(html); // the one element may be moved onto itself
    document.removeChild(html);
    expect(document.documentElement).toBeNull();
    expect(document.head).toBeNull();
    expect(document.body).toBeNull();
    document.appendChild(html);
    expect(document.documentElement).toBe(html);
  });
});

describe("random operations agree with a plain array model", () => {
  it("appendChild, insertBefore and removeChild keep the same order", () => {
    assertProperty(
      Gen.list(0, 40, Gen.u8()),
      (ops) => {
        const { document } = env();
        const parent = document.createElement("ul");
        const model: Node[] = [];
        for (const op of ops) {
          if (op % 3 === 0 && model.length > 0) {
            parent.removeChild(model.splice(op % model.length, 1)[0]);
          } else if (op % 3 === 1 && model.length > 0) {
            const moved = model.splice((op >> 2) % model.length, 1)[0];
            const at = op % (model.length + 1);
            parent.insertBefore(moved, model[at] ?? null);
            model.splice(at, 0, moved);
          } else {
            model.push(parent.appendChild(document.createElement("li")));
          }
          if (parent.childNodes.length !== model.length) return false;
          for (let i = 0; i < model.length; i++) if (parent.childNodes[i] !== model[i]) return false;
          if (parent.firstChild !== (model[0] ?? null)) return false;
          if (parent.lastChild !== (model[model.length - 1] ?? null)) return false;
        }
        return true;
      },
      { numTests: 200, seed: 0x0525n },
    );
  });
});
