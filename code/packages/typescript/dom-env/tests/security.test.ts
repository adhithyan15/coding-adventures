/**
 * CWE emulation for the tree and document modules (BR05 §8.1). Each block
 * throws hostile input of one class at the real code.
 *
 * Applicable to this slice: CWE-20, 79/94/95, 117, 178, 400, 407, 674, 770,
 * 843, 918, 1284, 1321.
 *
 * Judged not applicable to the tree and document, and why:
 *
 * | CWE | why not here |
 * |---|---|
 * | 22, 73 path traversal | no filesystem |
 * | 78, 89 command and query injection | nothing is executed or queried |
 * | 83, 116 output encoding | there is no serializer until slice 6 |
 * | 248 throwing listener, 835 re-entry | events: see `events-security.test.ts` |
 * | 352, 601 request forgery, redirect | no network, no navigation |
 * | 502 deserialization | nothing is deserialized; markup parsing is slice 6 |
 * | 668 state shared across runs | no cookie, storage or cache exists |
 * | 1333 regex denial of service | no regular expression is applied to input: names and tokens are scanned by plain loops |
 * | 362 races | single-threaded; every change is synchronous and whole |
 */
import { assertProperty, describe, expect, fuzzTarget, Gen, it } from "@coding-adventures/test-bootstrap";
import {
  createDomEnvBudget,
  createDomEnvironment,
  DEFAULT_DOM_ENV_BUDGET,
  DomBudgetError,
  DomError,
  DomRefusedError,
  HTML_NAMESPACE,
  SVG_NAMESPACE,
} from "../src/index.js";
import type { DomEnvBudget, Element, Node } from "../src/index.js";
import { env, metered, outline } from "./support.js";

/** The limit a `DomBudgetError` names, or what else happened. */
function limit(fn: () => unknown): string {
  try {
    fn();
  } catch (error) {
    return error instanceof DomBudgetError ? error.limit : (error as Error).name;
  }
  return "nothing thrown";
}

/** A chain of `length` elements, built top down; returns both ends. */
function chain(document: ReturnType<typeof env>["document"], length: number): [Element, Element] {
  const top = document.createElement("div");
  let bottom: Element = top;
  for (let i = 1; i < length; i++) bottom = bottom.appendChild(document.createElement("div"));
  return [top, bottom];
}

const HOSTILE_NAMES = ["__proto__", "constructor", "prototype", "toString", "hasOwnProperty", "__defineGetter__"];

describe("CWE-1321 prototype pollution", () => {
  it("attribute names that name prototype members are only names", () => {
    const { document } = env();
    const div = document.createElement("div");
    for (const name of HOSTILE_NAMES) {
      expect(div.getAttribute(name)).toBeNull();
      expect(div.hasAttribute(name)).toBe(false);
      div.setAttribute(name, "polluted");
      expect(div.getAttribute(name)).toBe("polluted");
    }
    expect(div.attributes.length).toBe(HOSTILE_NAMES.length);
    expect(Object.getOwnPropertyNames(Object.prototype).includes("polluted")).toBe(false);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(typeof {}.toString).toBe("function");
    for (const name of HOSTILE_NAMES) div.removeAttribute(name);
    expect(div.attributes.length).toBe(0);
  });

  it("tag names, class tokens and collection keys do not reach a prototype", () => {
    const { document, HTMLElement } = env();
    for (const name of HOSTILE_NAMES) {
      const made = document.createElement(name);
      expect(Object.getPrototypeOf(made)).toBe(HTMLElement.prototype);
    }
    const div = document.createElement("div");
    div.classList.add("__proto__", "constructor");
    expect(div.classList.contains("__proto__")).toBe(true);
    expect(div.classList.contains("toString")).toBe(false);
    expect((div.childNodes as unknown as Record<string, unknown>).polluted).toBeUndefined();
  });

  it("node properties: instances take expandos, classes and prototypes take nothing", () => {
    const made = env();
    const div = made.document.createElement("div") as unknown as Record<string, unknown>;
    div["__reactFiber$x"] = { tag: 5 };
    expect((div["__reactFiber$x"] as { tag: number }).tag).toBe(5);
    expect(() => {
      (made.document.createElement("p") as unknown as { __proto__: Record<string, unknown> }).__proto__.polluted = 1;
    }).toThrow(TypeError);
    const {
      document, addEventListener, removeEventListener, dispatchEvent, getComputedStyle,
      matchMedia, requestAnimationFrame, cancelAnimationFrame, navigator, location, devicePixelRatio,
      ...classes
    } = made;
    expect(Object.isExtensible(document)).toBe(true);
    for (const value of [
      addEventListener, removeEventListener, dispatchEvent, getComputedStyle,
      matchMedia, requestAnimationFrame, cancelAnimationFrame, navigator, location,
    ]) {
      expect(Object.isFrozen(value)).toBe(true);
    }
    expect(devicePixelRatio).toBe(1);
    for (const Class of Object.values(classes)) {
      for (let at: object | null = Class.prototype; at !== null && at !== Object.prototype; at = Object.getPrototypeOf(at)) {
        expect(Object.isFrozen(at)).toBe(true);
      }
      expect(Object.isFrozen(Class)).toBe(true);
    }
    const list = document.body!.childNodes;
    for (const collection of [list, document.body!.attributes, document.body!.classList]) {
      expect(Object.isFrozen(Object.getPrototypeOf(collection))).toBe(true);
    }
    document.body!.setAttribute("a", "1");
    expect(Object.isFrozen(Object.getPrototypeOf(document.body!.getAttributeNode("a")))).toBe(true);
    expect(Object.isFrozen(createDomEnvironment)).toBe(true);
    expect(Object.isFrozen(DEFAULT_DOM_ENV_BUDGET)).toBe(true);
  });

  it("nodes cannot be forged or constructed by a caller (CWE-843)", () => {
    const made = env();
    // `FormData`, `MutationObserver` and `EventTarget` are the classes a caller may construct.
    const {
      document, FormData: _data, MutationObserver: _observer, EventTarget: _target, navigator, location, devicePixelRatio,
      addEventListener, removeEventListener, dispatchEvent, getComputedStyle,
      matchMedia, requestAnimationFrame, cancelAnimationFrame,
      ...classes
    } = made;
    for (const Class of Object.values(classes)) {
      expect(() => Reflect.construct(Class, [])).toThrow(TypeError);
    }
    const attributes = document.createElement("div");
    attributes.setAttribute("a", "1");
    const Attr = Object.getPrototypeOf(attributes.getAttributeNode("a")).constructor as new (...args: unknown[]) => unknown;
    expect(() => new Attr()).toThrow(TypeError);
    expect(() => (Attr as unknown as { write(...args: unknown[]): void }).write(null, null, "x")).toThrow(TypeError);
    expect(() => (Attr as unknown as { read(...args: unknown[]): void }).read(null, null)).toThrow(TypeError);
  });
});

describe("CWE-674 deep trees", () => {
  it("allows exactly maxDepth nodes on a path and refuses one more", () => {
    const { document } = env();
    // document, html and body are three of the 512, and the leaf is one more.
    const [top, bottom] = chain(document, DEFAULT_DOM_ENV_BUDGET.maxDepth - 4);
    document.body!.appendChild(top);
    const holder = bottom.appendChild(document.createElement("i"));
    expect(limit(() => holder.appendChild(document.createElement("b")))).toBe("maxDepth");
    expect(limit(() => holder.appendChild(document.createTextNode("leaf")))).toBe("maxDepth");
    expect(holder.childNodes.length).toBe(0);
    expect(limit(() => chain(document, 600))).toBe("maxDepth");
  });

  it("measures the whole subtree being moved, not only its root", () => {
    const { document } = env({ maxDepth: 8 });
    const [top] = chain(document, 6); // html and body leave room for 5
    expect(limit(() => document.body!.appendChild(top))).toBe("maxDepth");
    expect(top.parentNode).toBeNull();
    const [fits] = chain(document, 5);
    expect(limit(() => document.body!.appendChild(fits))).toBe("nothing thrown");
    // More nodes than levels: the subtree has to be walked, and it is shallow.
    const wide = document.createElement("ul");
    for (let i = 0; i < 20; i++) wide.appendChild(document.createElement("li")).textContent = "t";
    expect(limit(() => document.body!.appendChild(wide))).toBe("nothing thrown");
  });

  it("textContent cannot add a node below the deepest level", () => {
    const { document } = env({ maxDepth: 4 });
    const [top, bottom] = chain(document, 4);
    expect(limit(() => (bottom.textContent = "x"))).toBe("maxDepth");
    expect(bottom.childNodes.length).toBe(0);
    expect(top.textContent).toBe("");
  });

  it("no walk recurses, even when the budget allows a very deep tree", () => {
    const { document } = env({ maxDepth: 30_000 });
    const top = document.createElement("div");
    let bottom: Element = top;
    // Built bottom up, so that each append measures a short subtree.
    for (let i = 0; i < 20_000; i++) {
      const parent = document.createElement("div");
      if (i === 0) bottom = top;
      else parent.appendChild(top.firstChild!);
      top.appendChild(parent);
    }
    bottom.id = "bottom";
    let leaf: Element = top;
    while (leaf.firstElementChild !== null) leaf = leaf.firstElementChild as Element;
    leaf.textContent = "deep";
    expect(limit(() => document.body!.appendChild(top))).toBe("nothing thrown");
    expect(top.textContent).toBe("deep");
    expect(leaf.getRootNode()).toBe(document);
    expect(document.contains(leaf)).toBe(true);
    expect(document.getElementById("nowhere")).toBeNull();
  });
});

describe("CWE-400 and CWE-770 wide trees, attribute floods and huge strings", () => {
  it("bounds the nodes of one tree, attached or not", () => {
    const { document } = env({ maxNodes: 10 });
    const div = document.createElement("div");
    for (let i = 0; i < 9; i++) div.appendChild(document.createTextNode(""));
    expect(limit(() => div.appendChild(document.createTextNode("")))).toBe("maxNodes");
    expect(div.childNodes.length).toBe(9);
    // Moving inside a full tree adds nothing.
    expect(limit(() => div.appendChild(div.firstChild!))).toBe("nothing thrown");
    // The document tree has four nodes already.
    expect(limit(() => document.body!.appendChild(div))).toBe("maxNodes");
    div.textContent = "one";
    expect(limit(() => document.body!.appendChild(div))).toBe("nothing thrown");
    const full = document.createElement("p");
    for (let i = 0; i < 9; i++) full.appendChild(document.createElement("i"));
    expect(limit(() => ((full.firstChild as Element).textContent = "x"))).toBe("maxNodes");
    expect(limit(() => (full.textContent = "x"))).toBe("nothing thrown");
  });

  it("counts removed subtrees out again", () => {
    const { document } = env({ maxNodes: 8 });
    for (let i = 0; i < 100; i++) {
      const div = document.body!.appendChild(document.createElement("div"));
      div.textContent = "x";
      document.body!.removeChild(div);
    }
    expect(document.body!.childNodes.length).toBe(0);
  });

  it("bounds the text and attribute bytes of one tree", () => {
    const { document } = env({ maxTreeBytes: 20 });
    const body = document.body!;
    body.setAttribute("ab", "cd"); // 4 bytes: a name and a value
    body.appendChild(document.createTextNode("é€")); // 5 bytes
    const text = body.appendChild(document.createTextNode("12345678901")); // 11 bytes: full
    expect(limit(() => text.data.length)).toBe("nothing thrown");
    // Every way of adding one more byte is refused, and changes nothing.
    expect(limit(() => (text.data = "123456789012"))).toBe("maxTreeBytes");
    expect(limit(() => (text.nodeValue = "123456789012"))).toBe("maxTreeBytes");
    expect(limit(() => body.setAttribute("ab", "cde"))).toBe("maxTreeBytes");
    expect(limit(() => body.setAttribute("e", ""))).toBe("maxTreeBytes");
    expect(limit(() => body.appendChild(document.createTextNode("x")))).toBe("maxTreeBytes");
    expect([body.getAttribute("ab"), body.textContent]).toEqual(["cd", "é€12345678901"]);
    // Moving within the tree adds nothing.
    expect(limit(() => body.appendChild(body.firstChild!))).toBe("nothing thrown");
    // Shrinking, removing an attribute and removing a node give bytes back.
    text.data = "1";
    body.removeAttribute("ab");
    expect(limit(() => body.setAttribute("k", "123456789012"))).toBe("nothing thrown"); // 6 + 13
    body.removeChild(text);
    expect(limit(() => body.setAttribute("k", "1234567890123"))).toBe("nothing thrown"); // 5 + 14
    expect(limit(() => body.setAttribute("k", "12345678901234567890"))).toBe("maxTreeBytes");
  });

  it("counts a detached tree separately, and textContent against what it replaces", () => {
    const { document } = env({ maxTreeBytes: 10 });
    const div = document.createElement("div");
    div.setAttribute("a", "b"); // 2 bytes, kept by every textContent below
    div.textContent = "12345678";
    div.textContent = "abcdefgh"; // replaces, so it still fits
    expect(limit(() => (div.textContent = "123456789"))).toBe("maxTreeBytes");
    expect(div.textContent).toBe("abcdefgh");
    expect(limit(() => document.body!.appendChild(div))).toBe("nothing thrown");
    const other = document.createTextNode("x");
    expect(limit(() => document.body!.appendChild(other))).toBe("maxTreeBytes");
    expect(other.parentNode).toBeNull();
    expect(limit(() => document.createTextNode("12345678901"))).toBe("maxTreeBytes");
  });

  it("stays linear for a very wide tree drained from the front (CWE-407)", () => {
    const { document } = env();
    const list = document.createElement("ul");
    for (let i = 0; i < 50_000; i++) list.appendChild(document.createElement("li"));
    let seen = 0;
    for (let i = 0; i < list.childNodes.length; i++) seen += list.childNodes[i].nodeType;
    expect(seen).toBe(50_000);
    while (list.childNodes.length > 0) list.removeChild(list.childNodes[0]);
    expect(list.firstChild).toBeNull();
  });

  it("keeps indexed reads cheap while children are removed (CWE-407)", () => {
    for (const at of [1, 10_000]) {
      const { document, meter } = metered();
      const list = document.createElement("ul");
      for (let i = 0; i < 20_000; i++) list.appendChild(document.createElement("li"));
      const before = meter.total;
      meter.fuel = before + 20_000;
      while (list.childNodes.length > at) list.removeChild(list.childNodes[at]);
      expect(list.childNodes.length).toBe(at);
      expect(meter.total - before).toBeLessThanOrEqual(20_000);
    }
  });

  it("property: an indexed read is right after any mix of changes", () => {
    assertProperty(
      Gen.list(20, 120, Gen.u8()),
      (bytes) => {
        const { document } = env();
        const parent = document.createElement("ul");
        const model: Node[] = [];
        for (let i = 0; i < 12; i++) model.push(parent.appendChild(document.createElement("li")));
        for (let i = 0; i + 2 < bytes.length; i += 3) {
          const [op, x, y] = [Number(bytes[i]) % 3, Number(bytes[i + 1]), Number(bytes[i + 2])];
          if (op === 0 && model.length > 0) {
            parent.removeChild(model.splice(x % model.length, 1)[0]);
          } else if (op === 1) {
            const at = x % (model.length + 1);
            const made = document.createElement("li");
            parent.insertBefore(made, model[at] ?? null);
            model.splice(at, 0, made);
          }
          const read = y % (model.length + 1);
          if (parent.childNodes[read] !== model[read]) return false;
        }
        return true;
      },
      { numTests: 400, seed: 0x407n },
    );
  });

  it("keeps far-apart indexed reads of an unchanged list linear (CWE-407)", () => {
    const { document, meter } = metered();
    const list = document.createElement("ul");
    const items: Node[] = [];
    for (let i = 0; i < 40_000; i++) items.push(list.appendChild(document.createElement("li")));
    const nodes = list.childNodes;
    const before = meter.total;
    meter.fuel = before + 3 * items.length;
    let wrong = 0;
    for (let i = 0; i < 20_000; i++) {
      if (nodes[i] !== items[i] || nodes[i + 20_000] !== items[i + 20_000]) wrong++;
    }
    expect(wrong).toBe(0);
    expect(meter.total - before).toBeLessThanOrEqual(3 * items.length);
    // A change drops the snapshot: the next reads see the new list.
    list.removeChild(items[0]);
    meter.fuel = Infinity;
    expect([nodes[0] === items[1], nodes[20_000] === items[20_001], nodes[39_998] === items[39_999]]).toEqual([
      true,
      true,
      true,
    ]);
  });

  it("measures a wide subtree once, however often it moves (CWE-407)", () => {
    const { document, meter } = metered();
    const wide = document.createElement("ul");
    for (let i = 0; i < 50_000; i++) wide.appendChild(document.createElement("li"));
    const shallow = document.body!.appendChild(document.createElement("div"));
    const deep = shallow.appendChild(document.createElement("div")).appendChild(document.createElement("div"));
    const before = meter.total;
    meter.fuel = before + 100_000;
    for (let i = 0; i < 500; i++) {
      deep.appendChild(wide);
      shallow.appendChild(wide);
      shallow.removeChild(wide);
    }
    expect(meter.total - before).toBeLessThanOrEqual(100_000);
  });

  it("measures again once a moved subtree has grown deeper", () => {
    const { document } = env({ maxDepth: 6 });
    const wide = document.createElement("ul");
    for (let i = 0; i < 8; i++) wide.appendChild(document.createElement("li"));
    const holder = document.body!.appendChild(document.createElement("div"));
    holder.appendChild(wide); // levels 5 and 6
    holder.removeChild(wide);
    (wide.firstChild as Element).appendChild(document.createElement("b"));
    expect(limit(() => holder.appendChild(wide))).toBe("maxDepth");
    expect(limit(() => document.body!.appendChild(wide))).toBe("nothing thrown");
    expect(limit(() => holder.appendChild(wide))).toBe("maxDepth");
    expect(wide.parentNode).toBe(document.body);
  });

  it("remembers a class split until class is set or removed (CWE-770)", () => {
    const { document, meter } = metered();
    const div = document.createElement("div");
    const cost = (read: () => unknown): number => {
      const before = meter.total;
      read();
      return meter.total - before;
    };
    div.className = "a b";
    expect(cost(() => div.classList.length)).toBe(3);
    expect(cost(() => div.classList.length)).toBe(0);
    div.removeAttribute("CLASS");
    expect(div.classList.length).toBe(0);
    div.setAttribute("class", "a b");
    expect(cost(() => div.classList.length)).toBe(3);
    div.setAttribute("class", "a b");
    expect(cost(() => div.classList.length)).toBe(3);
    div.setAttribute("title", "other attributes leave it alone");
    expect(cost(() => div.classList.length)).toBe(0);
  });

  it("reads a 1 MiB class value item by item in linear work (CWE-407)", () => {
    const { document, meter } = metered();
    const div = document.createElement("div");
    const names: string[] = [];
    for (let i = 0, length = 0; (length += `c${i} `.length) <= 1024 * 1024; i++) names.push(`c${i}`);
    div.className = names.join(" ");
    const size = div.className.length;
    expect(size).toBeGreaterThan(1024 * 1024 - 16);
    meter.fuel = meter.total + size;
    const before = meter.total;
    const list = div.classList;
    let wrong = 0;
    for (let i = 0; i < list.length; i++) if (list[i] !== names[i] || list.item(i) !== names[i]) wrong++;
    expect([wrong, list.length, [...list].length]).toEqual([0, names.length, names.length]);
    expect(meter.total - before).toBe(size);
  });

  it("bounds attributes per element", () => {
    const { document } = env();
    const div = document.createElement("div");
    const max = DEFAULT_DOM_ENV_BUDGET.maxAttributesPerElement;
    for (let i = 0; i < max; i++) div.setAttribute(`data-${i}`, "");
    expect(limit(() => div.setAttribute("one-more", ""))).toBe("maxAttributesPerElement");
    expect(limit(() => div.setAttribute("data-0", "again"))).toBe("nothing thrown");
    expect(div.attributes.length).toBe(max);
  });

  it("bounds names, values and text, counting UTF-8 bytes, and truncates nothing", () => {
    const { document } = env({ maxNameBytes: 4, maxValueBytes: 4, maxTextBytes: 4 });
    const div = document.createElement("div");
    const ok = ["abcd", "éé", "€a", "\u{1f600}"];
    const over = ["abcde", "ééa", "€€", "\u{1f600}a", "\ud800\ud800", "\udc00a\udc00", "x".repeat(1_000_000)];
    for (const text of ok) {
      expect(limit(() => div.setAttribute("v", text))).toBe("nothing thrown");
      expect(limit(() => document.createTextNode(text))).toBe("nothing thrown");
    }
    div.setAttribute("v", "kept");
    const node = document.createTextNode("kept");
    for (const text of over) {
      expect(limit(() => div.setAttribute("v", text))).toBe("maxValueBytes");
      expect(limit(() => document.createTextNode(text))).toBe("maxTextBytes");
      expect(limit(() => (node.nodeValue = text))).toBe("maxTextBytes");
    }
    expect([div.getAttribute("v"), node.nodeValue]).toEqual(["kept", "kept"]);
    expect(limit(() => div.setAttribute("abcde", ""))).toBe("maxNameBytes");
    expect(div.getAttribute("x".repeat(1_000_000))).toBeNull();
    div.removeAttribute("x".repeat(1_000_000));
    expect(limit(() => document.createElement("abcde"))).toBe("maxNameBytes");
    div.textContent = "old!";
    expect(limit(() => (div.textContent = "too long"))).toBe("maxTextBytes");
    expect(div.textContent).toBe("old!");
  });

  it("bounds one textContent result, however many nodes share a string", () => {
    const { document } = env({ maxTextOutputBytes: 10 });
    const div = document.createElement("div");
    div.appendChild(document.createTextNode("12345"));
    div.appendChild(document.createTextNode("12345"));
    expect(div.textContent).toBe("1234512345");
    div.appendChild(document.createTextNode("!"));
    expect(limit(() => div.textContent)).toBe("maxTextOutputBytes");
  });

  it("validates the limits themselves (CWE-1284)", () => {
    for (const value of [0, -1, 1.5, NaN, Infinity, "10", undefined]) {
      expect(() => createDomEnvBudget({ maxDepth: value as number })).toThrow(TypeError);
    }
    expect(() => createDomEnvBudget({ maxDeptth: 1 } as Partial<DomEnvBudget>)).toThrow(TypeError);
    expect(() => createDomEnvBudget(null as unknown as Partial<DomEnvBudget>)).toThrow(TypeError);
    expect(createDomEnvBudget(Object.create({ maxDepth: NaN })).maxDepth).toBe(512);
    let reads = 0;
    const shifting = Object.defineProperty({}, "maxDepth", { enumerable: true, get: () => (++reads === 1 ? 5 : NaN) });
    const budget = createDomEnvBudget(shifting);
    expect([budget.maxDepth, reads, Object.isFrozen(budget)]).toEqual([5, 1, true]);
  });
});

describe("CWE-20 invalid names and namespaces", () => {
  const BAD = ["", " ", "a b", "a<b", "a>b", "a/b", 'a"b', "a'b", "a=b", "a`b", "a\0b", "a\nb", "a\u007fb", "a\u0085b", "\ud800", "a\udc00", "a\ud800b"];

  it("refuses them as element and attribute names, and changes nothing", () => {
    const { document } = env();
    const div = document.createElement("div");
    for (const bad of BAD) {
      expect(() => div.setAttribute(bad, "v")).toThrow(DomError);
      expect(() => document.createElement(bad)).toThrow(DomError);
      expect(() => document.createElementNS(SVG_NAMESPACE, bad)).toThrow(DomError);
    }
    expect(div.attributes.length).toBe(0);
    for (const bad of ["1a", "-a", ".a", "#a"]) expect(() => document.createElement(bad)).toThrow(DomError);
    for (const good of ["_a", "é", "x-y.z", "h1", "a\u{1f600}"]) expect(document.createElement(good).nodeType).toBe(1);
    div.setAttribute("1", "a name may start with a digit");
    expect(div.hasAttribute("1")).toBe(true);
  });

  it("property: any string is either refused with a typed error or cannot look like markup", () => {
    const unit = Gen.oneOf(Gen.integer(0, 0x7f), Gen.integer(0, 0xffff));
    assertProperty(
      Gen.list(0, 8, unit),
      (units) => {
        const name = String.fromCharCode(...units.map(Number));
        const div = env().document.createElement("div");
        try {
          div.setAttribute(name, "v");
        } catch (error) {
          return error instanceof DomError && div.attributes.length === 0;
        }
        const stored = div.attributes[0].name;
        return div.getAttribute(name) === "v" && ![...stored].some((c) => c <= " " || "\"'/<=>`".includes(c));
      },
      { numTests: 500, seed: 0x20n },
    );
  });

  it("fuzz: bytes as names never escape the two typed errors", () => {
    const decoder = new TextDecoder();
    const seeds = ["href", "__proto__", "on click", "<script>", "sCrIpT", "svg:rect"].map((s) => new TextEncoder().encode(s));
    const report = fuzzTarget(seeds, { maxIterations: 2000, seed: 0xc0den, maxInputLen: 64 }, (bytes) => {
      const name = decoder.decode(bytes);
      const { document } = env({ maxNameBytes: 32 });
      const attempts: (() => Element | void)[] = [
        () => document.createElement(name),
        () => document.createElementNS(HTML_NAMESPACE, name),
        () => document.createElement("div").setAttribute(name, name),
      ];
      for (const attempt of attempts) {
        try {
          const made = attempt();
          if (made !== undefined && made.localName.toLowerCase() === "script") {
            return { status: "crash", kind: "script-created", frames: [] };
          }
        } catch (error) {
          if (!(error instanceof DomError || error instanceof DomBudgetError || error instanceof DomRefusedError)) {
            return { status: "crash", kind: (error as Error).name, frames: [] };
          }
        }
      }
      return { status: "pass" };
    });
    expect(report.crashes).toEqual([]);
    expect(report.clean).toBe(true);
  });

  it("folds only ASCII case (CWE-178)", () => {
    const { document } = env();
    const div = document.createElement("div");
    div.setAttribute("\u212A", "kelvin");
    expect(div.getAttribute("k")).toBeNull();
    expect(document.createElement("\u0130").tagName).toBe("\u0130");
  });
});

describe("CWE-79, 94 and 95: nothing runs", () => {
  it("creates no script element, in any spelling or namespace", () => {
    const { document } = env();
    for (const name of ["script", "SCRIPT", "ScRiPt"]) {
      expect(() => document.createElement(name)).toThrow(DomRefusedError);
      expect(() => document.createElementNS(HTML_NAMESPACE, name)).toThrow(DomRefusedError);
      expect(() => document.createElementNS(SVG_NAMESPACE, name)).toThrow(DomRefusedError);
    }
    expect(() => document.createElementNS(SVG_NAMESPACE, "x:script")).toThrow(DomError);
  });

  it("handler attributes, script URLs and markup text are inert data", () => {
    const { document, MouseEvent } = env();
    const probe = { ran: false };
    const link = document.createElement("a") as unknown as Element & { onclick?: unknown; probe?: typeof probe };
    link.probe = probe;
    for (const [name, value] of [
      ["onclick", "this.probe.ran = true"],
      ["onerror", "this.probe.ran = true"],
      ["href", "javascript:this.probe.ran=true"],
      ["href", " JaVaScRiPt:\tthis.probe.ran=true"],
    ]) {
      link.setAttribute(name, value);
      expect(link.getAttribute(name)).toBe(value);
    }
    link.dispatchEvent(new MouseEvent("click"));
    // The attribute gives the property nothing, and a click runs nothing.
    expect(link.onclick).toBeNull();
    expect(probe.ran).toBe(false);
    link.textContent = "<script>this.probe.ran = true</script><img src=x onerror=1>";
    expect(link.childNodes.length).toBe(1);
    expect(link.firstElementChild).toBeNull();
    expect(outline(link)).toContain("<script>");
  });
});

describe("CWE-693: an instance cannot talk its way past a limit", () => {
  const shadow = (node: object, member: string, value: unknown): void => {
    Object.defineProperty(node, member, { get: () => value, configurable: true });
  };

  it("ignores a shadowed getRootNode, firstElementChild or nodeValue", () => {
    const { document } = env({ maxTreeBytes: 10, maxTextOutputBytes: 10, maxNodes: 12 });
    const body = document.body!;
    const text = body.appendChild(document.createTextNode("12345"));
    body.appendChild(document.createTextNode("12345"));
    const fake = document.createElement("i");
    for (const node of [document, body, text]) shadow(node, "getRootNode", () => fake);
    expect(limit(() => (text.data = "123456"))).toBe("maxTreeBytes");
    expect(limit(() => body.setAttribute("a", ""))).toBe("maxTreeBytes");
    expect(limit(() => (body.textContent = "12345678901"))).toBe("maxTreeBytes");
    const extra = document.createTextNode("x");
    shadow(extra, "getRootNode", () => document);
    expect(limit(() => body.appendChild(extra))).toBe("maxTreeBytes");
    expect(body.textContent).toBe("1234512345");

    // The setter that replaces children asks for the root too. Once from a
    // detached element, once with only the node limit to stop it.
    const holder = body.appendChild(document.createElement("div"));
    shadow(holder, "getRootNode", () => holder);
    expect(limit(() => (holder.textContent = "x"))).toBe("maxTreeBytes");
    expect(holder.childNodes.length).toBe(0);
    const small = env({ maxNodes: 5 }).document;
    const last = small.body!.appendChild(small.createElement("div"));
    shadow(last, "getRootNode", () => last);
    expect(limit(() => (last.textContent = "x"))).toBe("maxNodes");
    body.removeChild(holder);

    shadow(document, "firstElementChild", null);
    expect(limit(() => document.appendChild(fake))).toBe("HierarchyRequestError");
    expect(document.childNodes.length).toBe(1);

  });

  it("measures textContent from the stored data, not from a shadowed nodeValue", () => {
    const { document } = env({ maxTextOutputBytes: 6 });
    const div = document.createElement("div");
    for (let i = 0; i < 2; i++) shadow(div.appendChild(document.createTextNode("abcd")), "nodeValue", "");
    expect(limit(() => div.textContent)).toBe("maxTextOutputBytes");
  });
});

describe("the injected meter (BR05 §3)", () => {
  it("hears only its own environment", () => {
    const one = metered();
    const two = metered();
    const quiet = one.meter.total;
    two.document.body!.className = "a b c";
    expect(two.document.body!.classList.length).toBe(3);
    expect([one.meter.total - quiet, two.meter.total]).toEqual([0, 5]);
  });

  it("can stop a move before anything changes", () => {
    const { document, meter } = metered({ maxDepth: 8 });
    const wide = document.createElement("ul");
    for (let i = 0; i < 20; i++) wide.appendChild(document.createElement("li"));
    const body = document.body!; // looked up first: that reads by index too
    meter.fuel = meter.total;
    expect(() => body.appendChild(wide)).toThrow("out of fuel");
    expect([wide.parentNode, body.childNodes.length]).toEqual([null, 0]);
  });

  it("refuses every change made from inside the meter, and keeps the tree whole", () => {
    let meddle: (() => void) | null = null;
    const made = createDomEnvironment({ window: {}, budget: { maxDepth: 8 }, meter: { step: () => meddle?.() } });
    const { document } = made;
    const body = document.body!;
    const outer = body.appendChild(document.createElement("div"));
    const text = outer.appendChild(document.createTextNode("t"));
    outer.setAttribute("class", "a b");
    const wide = document.createElement("ul");
    for (let i = 0; i < 20; i++) wide.appendChild(document.createElement("li"));
    const picture = outline(document.documentElement!);
    const changes: (() => unknown)[] = [
      () => wide.appendChild(outer), // would make a cycle with the move below
      () => body.removeChild(outer),
      () => (outer.textContent = "gone"),
      () => (text.data = "gone"),
      () => outer.setAttribute("title", "x"),
      () => outer.removeAttribute("class"),
      () => outer.classList.add("c"),
      () => document.createTextNode("x"),
    ];
    for (const change of changes) {
      meddle = change;
      // Measuring the wide list runs the meter in the middle of the move.
      const moved = document.createElement("ul");
      for (let i = 0; i < 20; i++) moved.appendChild(document.createElement("li"));
      expect(() => outer.appendChild(moved)).toThrow("dom-env refuses a change made from inside the meter");
      expect(moved.parentNode).toBeNull();
    }
    meddle = null;
    expect(outline(document.documentElement!)).toBe(picture);
    expect([outer.className, outer.getAttribute("title")]).toEqual(["a b", null]);
    // The flag is lowered again after a throw.
    expect(limit(() => outer.appendChild(wide))).toBe("nothing thrown");
  });

  it("does not report the meter's own reads back to it", () => {
    let calls = 0;
    let read: (() => void) | null = null;
    const meter = {
      step: (): void => {
        calls++;
        read?.();
      },
    };
    const { document } = createDomEnvironment({ window: {}, meter });
    const body = document.body!;
    read = () => void body.childNodes[0];
    calls = 0;
    body.className = "a";
    expect(body.classList.length).toBe(1);
    expect(calls).toBe(1);
  });

  it("must have a step method", () => {
    for (const meter of [null, 1, {}, { step: 1 }]) {
      expect(() => createDomEnvironment({ window: {}, meter: meter as never })).toThrow(TypeError);
    }
    // Only a meter the caller put on the options counts.
    const inherited = Object.assign(Object.create({ meter: null }), { window: {} }) as { window: object };
    expect(createDomEnvironment(inherited).document.body!.classList.length).toBe(0);
  });
});

describe("CWE-117: error messages never echo input", () => {
  it("names the rule or the limit, not the hostile string", () => {
    const marker = "FORGED";
    const hostile = `x\r\n\u001b[31m${marker} <y>`;
    const { document } = env({ maxNameBytes: 64, maxValueBytes: 4, maxTextBytes: 4, maxTreeBytes: 8 });
    const div = document.createElement("div");
    const attempts: (() => unknown)[] = [
      () => document.createElement(hostile),
      () => document.createElement(marker.repeat(20)),
      () => document.createElementNS(hostile, "a"),
      () => document.createElementNS(SVG_NAMESPACE, `${marker}:a`),
      () => div.setAttribute(hostile, ""),
      () => div.setAttribute("a", hostile),
      () => document.createTextNode(hostile),
      () => (div.textContent = hostile),
      () => div.classList.add(hostile),
      () => createDomEnvBudget({ [hostile]: 1 } as Partial<DomEnvBudget>),
      () => createDomEnvBudget({ maxDepth: hostile as unknown as number }),
      () => div.appendChild(hostile as unknown as Element),
      () => ((div.childNodes as unknown as Record<string, unknown>)[hostile] = 1),
      () => ((div.classList as unknown as Record<string, unknown>)[hostile] = 1),
      () => ((div.attributes as unknown as Record<string, unknown>).length = hostile),
      () => Object.defineProperty(div.childNodes, hostile, { value: 1 }),
      () => delete (div.childNodes as unknown as Record<string, unknown>)[hostile],
    ];
    for (const attempt of attempts) {
      let caught: Error | null = null;
      try {
        attempt();
      } catch (error) {
        caught = error as Error;
      }
      expect(caught).not.toBeNull();
      const report = `${caught!.name}: ${caught!.message}`;
      expect(report).not.toContain(marker);
      expect([...report].every((c) => c >= " " && c <= "~")).toBe(true);
    }
  });
});

describe("CWE-918: nothing is fetched or followed", () => {
  it("URL attributes are strings, and the elements have nothing that loads", () => {
    const { document } = env();
    for (const [tag, attribute] of [["img", "src"], ["iframe", "src"], ["a", "href"], ["form", "action"], ["link", "href"]]) {
      const element = document.body!.appendChild(document.createElement(tag));
      element.setAttribute(attribute, "http://169.254.169.254/latest/meta-data/");
      expect(element.getAttribute(attribute)).toBe("http://169.254.169.254/latest/meta-data/");
      for (const member of [attribute, "submit", "load"]) expect(member in element).toBe(false);
      // A click has no action that follows a URL; `onload` holds only what
      // code assigns.
      (element as unknown as { click(): void }).click();
      expect((element as unknown as Record<string, unknown>).onload).toBeNull();
    }
  });
});
