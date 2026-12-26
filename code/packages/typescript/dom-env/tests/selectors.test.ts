import { assertProperty, describe, expect, fuzzTarget, Gen, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError, DomError, DomSyntaxError, SVG_NAMESPACE } from "../src/index.js";
import type { DomEnvBudget } from "../src/index.js";
import { env } from "./support.js";

type Made = ReturnType<typeof env>;

function make(window: Made, tag: string, attributes: Record<string, string> = {}, ...children: any[]): any {
  const element = window.document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  for (const child of children) {
    element.appendChild(typeof child === "string" ? window.document.createTextNode(child) : child);
  }
  return element;
}

const connect = (window: Made, node: any): any => window.document.body!.appendChild(node);
const ids = (list: Iterable<any>): string[] => [...list].map((element) => element.id || element.localName);

/** `<div id=app class="a b"><ul role="list"><li/>…` */
function sample(window: Made = env()): { window: Made; app: any } {
  const app = make(
    window,
    "div",
    { id: "app", class: "a  b" },
    make(
      window,
      "ul",
      { id: "list", role: "list group", "data-x": "" },
      make(window, "li", { id: "one", class: "done" }, "text", make(window, "a", { id: "link", href: "/x" })),
      make(window, "li", { id: "two" }, make(window, "input", { id: "box", type: "CheckBox" })),
    ),
  );
  connect(window, app);
  return { window, app };
}

describe("the grammar of BR05 §6.5", () => {
  const { window, app } = sample();
  const all = (selector: string): string[] => ids(window.document.querySelectorAll(selector));

  it("matches each kind of simple selector", () => {
    const table: [string, string[]][] = [
      ["li", ["one", "two"]],
      ["LI", ["one", "two"]],
      ["#one", ["one"]],
      ["#ONE", []],
      [".done", ["one"]],
      [".a.b", ["app"]],
      [".DONE", []],
      ["[href]", ["link"]],
      ["[HREF]", ["link"]],
      ["[href='/x']", ["link"]],
      ['[href="/x"]', ["link"]],
      ["[ data-x = '' ]", ["list"]],
      ["[role~=list]", ["list"]],
      ["[role~=group]", ["list"]],
      ["[role~=lis]", []],
      ['[role~="list group"]', []],
      ['[role~=""]', []],
      ["[role=list]", []],
      ["input[type=checkbox]", ["box"]],
      ["[id=ONE]", []],
      ["li:not(.done)", ["two"]],
      ["li:NOT( #one )", ["two"]],
      ["ul :not(li)", ["link", "box"]],
      ["li:not([class])", ["two"]],
      [":not(*)", []],
      ["*#one", ["one"]],
      ["ul li a", ["link"]],
      ["div > ul > li", ["one", "two"]],
      ["div > li", []],
      ["#app li>a", ["link"]],
      ["  body\t>\n#app  ", ["app"]],
      ["a, li , #app", ["app", "one", "link", "two"]],
    ];
    for (const [selector, expected] of table) expect([selector, all(selector)]).toEqual([selector, expected]);
    expect(all("*").length).toBe(window.document.querySelectorAll("html, html *").length);
  });

  it("reads CSS escapes in names and strings", () => {
    const made = env();
    const odd = connect(made, make(made, "div", { id: ":r1:", class: "1x a.b -", title: 'say "hi"\\\n', lang: "é\u{1F600}" }));
    const found = (selector: string): boolean => made.document.querySelector(selector) === odd;
    for (const selector of [
      "#\\:r1\\:",
      "#\\3a r1\\3A ",
      "#\\00003Ar1\\:",
      ".\\31 x",
      ".a\\.b",
      '.\\-',
      '[title="say \\"hi\\"\\\\\\a "]',
      "[title='say \\\"hi\\\"\\\\\\00000a\r\n']",
      '[title="say \\"\\\nhi\\"\\\\\\a\t"]',
      '[title="say \\"\\\r\nhi\\"\\\\\\a\n"]',
      "[lang=é\u{1F600}]",
      '[lang="\\e9 \\1F600"]',
    ]) {
      expect([selector, found(selector)]).toEqual([selector, true]);
    }
    // Code points that are no character become U+FFFD, as does NUL.
    const lost = connect(made, make(made, "i", { title: "\ufffd\ufffd\ufffd\ufffd" }));
    expect(made.document.querySelector('[title="\\0 \\d800 \\110000 \0"]')).toBe(lost);
    const dashed = connect(made, make(made, "b", { class: "--x -y _z" }));
    expect(made.document.querySelector(".--x.-y._z")).toBe(dashed);
    expect(made.document.querySelector("\\62")).toBe(dashed);
    expect(made.document.querySelector("-none")).toBe(null);
  });

  it("matches SVG names by case", () => {
    const made = env();
    const svg = connect(made, made.document.createElementNS(SVG_NAMESPACE, "svg"));
    const shape = svg.appendChild(made.document.createElementNS(SVG_NAMESPACE, "foreignObject"));
    shape.setAttribute("viewBox", "0");
    shape.setAttribute("type", "A");
    const found = (selector: string): boolean => made.document.querySelector(selector) === shape;
    expect([found("svg > foreignObject"), found("foreignobject"), found("[viewBox]"), found("[viewbox]")]).toEqual([true, false, true, false]);
    expect([found("[type=A]"), found("[type=a]")]).toEqual([true, false]);
  });
});

describe("matches, closest, querySelector and querySelectorAll", () => {
  it("search descendants only, reading the selector against the whole tree", () => {
    const { window, app } = sample();
    const list = app.firstChild;
    expect(ids(list.querySelectorAll("div li"))).toEqual(["one", "two"]);
    expect(ids(list.querySelectorAll("ul"))).toEqual([]);
    expect(list.querySelector("#app a").id).toBe("link");
    expect(list.querySelector("#app")).toBe(null);
    expect(window.document.querySelector("html")!.localName).toBe("html");
    expect(window.document.querySelector("video")).toBe(null);
    const loose = make(window, "div", {}, make(window, "p", {}, make(window, "b")));
    expect(ids(loose.querySelectorAll("div > p > b"))).toEqual(["b"]);
    expect(ids(loose.querySelectorAll("body b"))).toEqual([]);
  });

  it("asks one element, or it and its ancestors", () => {
    const { window } = sample();
    const link = window.document.querySelector("#link") as any;
    expect([link.matches("ul a"), link.matches("ul"), link.matches("body > div a")]).toEqual([true, false, true]);
    expect(link.closest("li").id).toBe("one");
    expect(link.closest("a")).toBe(link);
    expect(link.closest("div, ul").id).toBe("list");
    expect(link.closest("table")).toBe(null);
  });

  it("gives a static list", () => {
    const { window, app } = sample();
    const list = window.document.querySelectorAll("li");
    app.textContent = "";
    expect([list.length, list[0] !== undefined, list.item(2)]).toEqual([2, true, null]);
  });

  it("reads the selector once, before the tree", () => {
    const { window, app } = sample();
    const selector = {
      toString() {
        app.firstChild.appendChild(make(window, "li", { id: "three" }));
        return "li";
      },
    };
    expect(ids(window.document.querySelectorAll(selector as never))).toEqual(["one", "two", "three"]);
  });

  it("does not go through accessors a page redefined", () => {
    const { window } = sample();
    const one = window.document.querySelector("#one") as any;
    for (const [name, value] of [["localName", "x"], ["parentNode", null], ["id", "x"], ["getAttribute", () => null]] as const) {
      Object.defineProperty(one, name, { configurable: true, value });
    }
    expect(window.document.querySelector("ul > li#one.done")).toBe(one);
  });
});

/** Selectors outside the subset, and malformed ones. */
const INVALID = [
  "", " ", ",", "a,", ",a", "a,,b", "a >", "> a", "a > > b", "a + b", "a ~ b", "a || b", "#", ".", "#1", ".1x", "1a", "-", "- a",
  "[", "[]", "[a", "[a=", "[a=b", "[a b]", "[a|=b]", "[a^=b]", "[a$=b]", "[a*=b]", "[a=b i]", "[a=1]", "[1]", "[a~b]",
  '[a="b]', '[a="b\nc"]', "[a='b\"]", '[a="\\', "svg|a", "a::before", "a:hover", ":first-child", ":scope > a", ":is(a)", ":has(a)", "a:",
  "a:not", "a:not()", "a:not(a b)", "a:not(a.b)", "a:not(a,b)", "a:not(a", ":not(:not(a))", "a!", "a{}", "a/**/b", "a\\", "a\\\nb",
  "[a]b", "*a", "a*", "()", '"a"', "a@b", "--",
];

describe("CWE-20 and CWE-117: what is not understood is refused, without quoting it", () => {
  it("throws SyntaxError from all four methods, with fixed text", () => {
    const { window, app } = sample();
    for (const selector of INVALID.filter((each) => each !== "--")) {
      for (const [method, target] of [
        ["querySelector", window.document],
        ["querySelectorAll", app],
        ["matches", app],
        ["closest", app],
      ] as const) {
        let thrown: unknown;
        try {
          (target as any)[method](selector);
        } catch (error) {
          thrown = error;
        }
        expect([selector, thrown instanceof DomSyntaxError]).toEqual([selector, true]);
        expect((thrown as Error).name).toBe("SyntaxError");
        expect((thrown as Error).message).toBe(`dom-env ${method}: SyntaxError`);
      }
    }
    expect(window.document.querySelector("--")).toBe(null); // a valid CSS name
  });
});

/** An environment whose meter adds up the work reported to it. */
function counted(budget: Partial<DomEnvBudget> = {}): Made & { work(): number } {
  let work = 0;
  const meter = { step: (amount: number): void => void (work += amount) };
  return { ...createDomEnvironment({ window: {}, meter, budget }), work: () => work };
}

/** A chain of `depth` spans under the body; returns the deepest. */
function chain(window: Made, depth: number): any {
  let at = connect(window, make(window, "span"));
  for (let i = 1; i < depth; i++) at = at.appendChild(make(window, "span"));
  return at;
}

describe("CWE-400, CWE-407 and CWE-1333: caps and cost", () => {
  const caps: [keyof DomEnvBudget, number, (n: number) => string][] = [
    ["maxSelectorLength", 20, (n) => "a".repeat(n)],
    ["maxSelectorsPerList", 3, (n) => Array(n).fill("a").join(",")],
    ["maxCompoundsPerSelector", 4, (n) => Array(n).fill("a").join(" > ")],
    ["maxSimplePerCompound", 5, (n) => `a${".b".repeat(n - 1)}`],
    ["maxSimplePerCompound", 2, (n) => ":not(*)".repeat(n)],
  ];

  it("allows exactly each cap and refuses one more (negative controls)", () => {
    for (const [limit, max, selector] of caps) {
      const window = env({ [limit]: max });
      expect(window.document.querySelector(selector(max))).toBe(null);
      expect(() => window.document.querySelector(selector(max + 1))).toThrow(limit);
    }
  });

  it("refuses a huge selector before reading it", () => {
    const window = env();
    expect(() => window.document.querySelector("!".repeat(1_000_000))).toThrow("maxSelectorLength");
  });

  it("does work linear in depth and in compounds, matched or not", () => {
    const cost = (depth: number, compounds: number): number => {
      const window = counted();
      const leaf = chain(window, depth);
      const before = window.work();
      // Every compound but the first can match anywhere; the first never does.
      expect(leaf.matches(`b ${Array(compounds).fill("span").join(" ")}`)).toBe(false);
      expect(window.document.querySelectorAll(`b ${Array(compounds).fill("span").join(" ")}`).length).toBe(0);
      return window.work() - before;
    };
    const base = cost(100, 8);
    expect(cost(400, 8) < base * 5).toBe(true);
    expect(cost(100, 32) < base * 5).toBe(true);
  });

  it("finds a long descendant chain over a deep tree without backing up", () => {
    const window = env();
    const leaf = chain(window, 500);
    expect(leaf.matches(Array(64).fill("span").join(" "))).toBe(true);
    expect(leaf.matches(`body > ${Array(63).fill("span").join(" ")}`)).toBe(true);
    expect(leaf.matches(`head ${Array(63).fill("span").join(" ")}`)).toBe(false);
  });

  it("bounds the steps of one query, and allows a cheaper one after", () => {
    const window = env({ maxSelectorSteps: 2000 });
    chain(window, 300);
    expect(() => window.document.querySelectorAll("b span span span span span span")).toThrow("maxSelectorSteps");
    expect(window.document.querySelector("span")).not.toBe(null);
    const long = connect(window, make(window, "i", { class: "x ".repeat(2000) }));
    expect(() => long.matches(".y")).toThrow("maxSelectorSteps");
    expect(() => long.matches("[class~=y]")).toThrow("maxSelectorSteps");
  });

  it("counts text nodes walked past and long attribute names as steps", () => {
    const window = env({ maxSelectorSteps: 500 });
    const box = connect(window, make(window, "div"));
    for (let i = 0; i < 600; i++) box.appendChild(window.document.createTextNode("t"));
    expect(() => box.querySelectorAll("p")).toThrow("maxSelectorSteps");
    box.textContent = "";
    for (let i = 0; i < 20; i++) box.appendChild(make(window, "i"));
    expect(box.querySelectorAll("[a]").length).toBe(0);
    expect(() => box.querySelectorAll(`[${"a".repeat(100)}]`)).toThrow("maxSelectorSteps");
  });

  it("charges queries to the task's work", () => {
    const window = counted({ maxWorkPerTask: 3000 });
    chain(window, 300);
    const button = connect(window, make(window, "div"));
    let thrown: unknown = null;
    button.addEventListener("click", () => {
      try {
        for (let i = 0; i < 1000; i++) window.document.querySelector("video");
      } catch (error) {
        thrown = error;
      }
    });
    button.click();
    expect((thrown as DomBudgetError).limit).toBe("maxWorkPerTask");
    expect(window.document.querySelector("video")).toBe(null);
  });

  it("can be stopped by the meter, which changes nothing", () => {
    let stop = false;
    const meter = {
      step(): void {
        if (stop) throw new Error("out of fuel");
      },
    };
    const window = createDomEnvironment({ window: {}, meter });
    stop = true;
    expect(() => window.document.querySelector("a")).toThrow("out of fuel");
  });
});

describe("CWE-1321 and CWE-843", () => {
  it("treats prototype names as ordinary text", () => {
    const window = env();
    for (const word of ["__proto__", "constructor", "toString", "hasOwnProperty"]) {
      expect(window.document.querySelector(`${word}, #${word}, .${word}, [${word}]`)).toBe(null);
      const node = connect(window, make(window, "div", { id: word, class: word, [word]: word }));
      expect(node.matches(`#${word}.${word}[${word}=${word}]`)).toBe(true);
    }
    expect(Object.getPrototypeOf({})).toBe(Object.prototype);
  });

  it("takes a missing selector for a TypeError, as WebIDL does", () => {
    const window = env();
    const element = connect(window, make(window, "undefined"));
    for (const method of ["matches", "closest", "querySelector", "querySelectorAll"]) {
      expect(() => (element as any)[method]()).toThrow(TypeError);
      expect(() => (element as any)[method]()).toThrow("an argument is required");
    }
    for (const method of ["querySelector", "querySelectorAll"]) {
      expect(() => (window.document as any)[method]()).toThrow("an argument is required");
    }
    // Passing `undefined` is not leaving it out: it is the text "undefined".
    expect(element.matches(undefined)).toBe(true);
    expect(window.document.querySelector(undefined as never)).toBe(element);
  });

  it("refuses borrowed methods", () => {
    const window = env();
    const element = make(window, "div");
    const text = window.document.createTextNode("t");
    for (const method of ["matches", "closest", "querySelector", "querySelectorAll"]) {
      for (const victim of [text, window.document, {}]) {
        expect(() => element[method].call(victim, "a")).toThrow(TypeError);
      }
    }
    for (const method of ["querySelector", "querySelectorAll"]) {
      for (const victim of [text, element, {}]) {
        expect(() => (window.document as any)[method].call(victim, "a")).toThrow(TypeError);
      }
    }
  });
});

// ── Against a reference matcher ────────────────────────────────────────────

interface Model {
  tag: string;
  id: string | null;
  classes: string[];
  role: string | null;
  parent: Model | null;
}

type Test = { kind: "type" | "id" | "class" | "role" | "roleWord"; value: string; negated: boolean };
type Complex = { tests: Test[]; child: boolean }[];

const TAGS = ["div", "span", "p"];
const WORDS = ["a", "b", "c"];

/** Choices read from generated bytes; past the end, the first choice. */
function reader(bytes: Uint8Array): (n: number) => number {
  let at = 0;
  return (n) => (bytes[at++] ?? 0) % n;
}

function satisfies(node: Model, test: Test): boolean {
  const found =
    test.kind === "type"
      ? node.tag === test.value
      : test.kind === "id"
        ? node.id === test.value
        : test.kind === "class"
          ? node.classes.includes(test.value)
          : test.kind === "role"
            ? node.role === test.value
            : node.role !== null && node.role.split(" ").includes(test.value);
  return found !== test.negated;
}

/** The obvious, backtracking matcher: slow, and easy to believe. */
function reference(node: Model, complex: Complex, i = complex.length - 1): boolean {
  if (!complex[i].tests.every((test) => satisfies(node, test))) return false;
  if (i === 0) return true;
  for (let up = node.parent; up !== null; up = up.parent) {
    if (reference(up, complex, i - 1)) return true;
    if (complex[i].child) return false;
  }
  return false;
}

function write(complex: Complex, next: (n: number) => number): string {
  const space = (): string => ["", " ", "\n\t"][next(3)];
  const one = (test: Test): string => {
    const quote = ['"', "'", ""][next(3)];
    const text =
      test.kind === "type"
        ? test.value
        : test.kind === "id"
          ? `#${test.value}`
          : test.kind === "class"
            ? `.${next(2) === 0 ? test.value : `\\${test.value.charCodeAt(0).toString(16)} `}`
            : `[${space()}role${space()}${test.kind === "role" ? "=" : "~="}${space()}${quote}${test.value}${quote}${space()}]`;
    return test.negated ? `:not(${space()}${text}${space()})` : text;
  };
  return complex
    .map((compound, i) => {
      const combinator = i === 0 ? "" : compound.child ? `${space()}>${space()}` : " ";
      return combinator + compound.tests.map(one).join("");
    })
    .join("");
}

function scenario(bytes: Uint8Array): { got: string; expected: string; selector: string } {
  const next = reader(bytes);
  const window = env();
  const models: Model[] = [];
  const elements: any[] = [];
  // `html` and `body` are above every generated element, and `:not` can match
  // them, so the reference knows them too.
  const bare = { id: null, classes: [], role: null };
  const html: Model = { ...bare, tag: "html", parent: null };
  const body: Model = { ...bare, tag: "body", parent: html };
  window.document.documentElement!.setAttribute("data-n", "html");
  window.document.body!.setAttribute("data-n", "body");
  const names = new Map<Model, string>([[html, "html"], [body, "body"]]);
  const count = 1 + next(12);
  for (let i = 0; i < count; i++) {
    const above = i === 0 ? -1 : next(i + 1) - 1;
    const model: Model = {
      tag: TAGS[next(3)],
      id: next(3) === 0 ? WORDS[next(3)] : null,
      classes: WORDS.filter(() => next(3) === 0),
      role: next(2) === 0 ? null : ["a", "b", "a b", ""][next(4)],
      parent: above < 0 ? body : models[above],
    };
    const attributes: Record<string, string> = {};
    if (model.id !== null) attributes.id = model.id;
    if (model.classes.length > 0) attributes.class = model.classes.join(" ");
    if (model.role !== null) attributes.role = model.role;
    const element = make(window, model.tag, attributes);
    element.setAttribute("data-n", `${i}`);
    (above < 0 ? window.document.body! : elements[above]).appendChild(element);
    models.push(model);
    elements.push(element);
    names.set(model, `${i}`);
  }
  const list: Complex[] = Array.from({ length: 1 + next(3) }, () =>
    Array.from({ length: 1 + next(4) }, () => ({
      child: next(2) === 0,
      tests: Array.from({ length: 1 + next(2) }, (_, i): Test => {
        const kinds = ["id", "class", "role", "roleWord", "type"] as const;
        const kind = kinds[next(i === 0 ? 5 : 4)];
        return { kind, value: kind === "type" ? TAGS[next(3)] : WORDS[next(3)], negated: next(4) === 0 };
      }),
    })),
  );
  const selector = list.map((complex) => write(complex, next)).join(",");
  // Document order, which is not the order of creation.
  const order = [...window.document.body!.querySelectorAll("*")].map((element: any) => element.getAttribute("data-n"));
  const expected = order.filter((n) => list.some((complex) => reference(models[Number(n)], complex)));
  const got = [...window.document.body!.querySelectorAll(selector)].map((element: any) => element.getAttribute("data-n"));
  const single = elements.map((element) => element.matches(selector));
  const nearest = elements.map((element) => element.closest(selector)?.getAttribute("data-n") ?? null);
  const wanted = models.map((model) => list.some((complex) => reference(model, complex)));
  const up = models.map((model) => {
    for (let at: Model | null = model; at !== null; at = at.parent) {
      if (list.some((complex) => reference(at!, complex))) return names.get(at)!;
    }
    return null;
  });
  return { got: JSON.stringify([got, single, nearest]), expected: JSON.stringify([expected, wanted, up]), selector };
}

describe("the matcher agrees with a reference matcher", () => {
  it("on generated trees and selectors", () => {
    let matched = 0;
    assertProperty(
      Gen.bytes(10, 160),
      (bytes) => {
        const { got, expected } = scenario(bytes);
        if (!got.startsWith("[[]")) matched++;
        return got === expected;
      },
      { numTests: 600, seed: 0x5e1ec7n },
    );
    expect(matched > 100).toBe(true); // the comparison is not of empty lists
  });
});

describe("fuzz: bytes as selectors", () => {
  it("only ever give a result, a SyntaxError or a budget error", () => {
    const decoder = new TextDecoder();
    const seeds = ["a > b c", '[a~="b"], :not(.c)', "#\\31 x", "*", "[a='\\\n']", "a:not([b=c])"].map((s) =>
      new TextEncoder().encode(s),
    );
    const { window, app } = sample();
    const report = fuzzTarget(seeds, { maxIterations: 4000, seed: 0x5e1n, maxInputLen: 48 }, (bytes) => {
      try {
        const selector = decoder.decode(bytes);
        window.document.querySelectorAll(selector);
        app.matches(selector);
      } catch (error) {
        if (!(error instanceof DomError || error instanceof DomBudgetError)) {
          return { status: "crash", kind: (error as Error).name, frames: [] };
        }
      }
      return { status: "pass" };
    });
    expect(report.crashes).toEqual([]);
    expect(report.clean).toBe(true);
  });
});
