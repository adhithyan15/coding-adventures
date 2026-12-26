import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError, DomError, SVG_NAMESPACE } from "../src/index.js";
import { env } from "./support.js";

type Made = ReturnType<typeof env>;

const connect = (window: Made, tag: string, attributes: Record<string, string> = {}): any => {
  const element = window.document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  return window.document.body!.appendChild(element);
};

describe("element.style is the style attribute", () => {
  it("writes properties as React does", () => {
    const window = env();
    const box = connect(window, "div");
    box.style.color = "red";
    box.style.marginTop = "0";
    box.style.setProperty("--gap", "4px");
    box.style.setProperty("Z-INDEX", 3, "important");
    box.style.WebkitLineClamp = 2;
    box.style.cssFloat = "left";
    expect(box.getAttribute("style")).toBe(
      "color: red; margin-top: 0; --gap: 4px; z-index: 3 !important; -webkit-line-clamp: 2; float: left;",
    );
    expect([box.style.color, box.style.marginTop, box.style.zIndex, box.style.float]).toEqual(["red", "0", "3", "left"]);
    expect([box.style.webkitLineClamp, box.style.getPropertyValue("--gap"), box.style.getPropertyValue("COLOR")]).toEqual(["2", "4px", "red"]);
    expect(box.style).toBe(box.style);
  });

  it("removes with an empty string or null, and ignores what changes nothing", () => {
    const window = env();
    const box = connect(window, "div", { style: "color: red; top: 0" });
    box.style.color = "";
    box.style.top = null;
    expect([box.getAttribute("style"), box.style.color]).toEqual(["", ""]);
    const plain = connect(window, "div");
    plain.style.color = "";
    plain.style.color = undefined;
    plain.style.setProperty("nonsense", "1");
    plain.style.setProperty("color", "red", "urgent");
    plain.style.setProperty("color", "red", null);
    plain.style.setProperty("color", "red");
    expect(plain.getAttribute("style")).toBe("color: red;");
    expect(plain.style.getPropertyValue("nonsense")).toBe("");
  });

  it("reads an attribute, skipping what is malformed, as CSS does", () => {
    const window = env();
    const box = connect(window, "div", {
      style:
        " COLOR : red ;;top; bogus: 1; left:; right: url('a;b:c') ;/* x; */ width: calc(1px + (2px));" +
        " height: 1px !important; height: 2px; bottom: 1 ! IMPORTANT ; margin: 1 !nope; --A: B; content: \"}\\\";\";" +
        " padding: ) ; border: {x} ; gap: [ ; ] ",
    });
    const read = (name: string): string => box.style.getPropertyValue(name);
    expect([read("color"), read("right"), read("width"), read("height"), read("bottom"), read("--A"), read("content")]).toEqual([
      "red",
      "url('a;b:c')",
      "calc(1px + (2px))",
      "1px",
      "1",
      "B",
      '"}\\";"',
    ]);
    expect(["top", "bogus", "left", "margin", "--a", "padding", "border"].map(read)).toEqual(Array(7).fill(""));
  });

  it("CWE-74: a value cannot end its declaration and start another", () => {
    const window = env();
    const box = connect(window, "div", { style: "color: blue" });
    for (const value of ["red; background: url(x)", "red !important", "a{b}", "'open", "f(open", "a)", "x /* open", "a\\", "'a\nb'"]) {
      box.style.color = value;
      expect([value, box.getAttribute("style")]).toEqual([value, "color: blue"]);
    }
    for (const name of ["--a:b", "--a;b", "--a b", "--a{", "--a(", "--a'"]) box.style.setProperty(name, "1");
    expect(box.getAttribute("style")).toBe("color: blue");
    box.style.content = "';'";
    expect(box.style.content).toBe("';'");
    box.style.color = "red /* note */";
    expect(box.style.color).toBe("red");
  });

  it("MEDIUM-3, CWE-74: an escaped space at the end cannot swallow the next declaration", () => {
    const window = env();
    const box = connect(window, "div", { style: "margin: 1px\\ ; display: none" });
    box.style.color = "red";
    expect([box.getAttribute("style"), (window.getComputedStyle(box) as any).display]).toEqual([
      "margin: 1px\\ ; display: none; color: red;",
      "none",
    ]);
    box.style.margin = "a\\ ";
    expect([box.style.margin, box.style.display]).toEqual(["a\\ ", "none"]);
    box.style.margin = "b\\\\ "; // an escaped backslash: the space may go
    expect(box.style.margin).toBe("b\\\\");
    for (const refused of ["c\\", "c\\\\\\", "c\\\n", "c\\\r"]) {
      box.style.margin = refused;
      expect([refused, box.style.margin]).toEqual([refused, "b\\\\"]);
    }
  });

  it("MEDIUM-3: what is written reads back the same, with trailing escapes", () => {
    const pieces = ["a", " ", "\\", "\\", "\\", ";", "\n", "\t", "'", '"', "/", "*", "(", ")"];
    const window = env();
    const box = connect(window, "div");
    let taken = 0;
    assertProperty(
      Gen.bytes(1, 8),
      (bytes) => {
        const value = [...bytes].map((byte) => pieces[byte % pieces.length]).join("");
        box.setAttribute("style", "left: 2px");
        box.style.margin = value;
        const stored = box.style.margin as string;
        box.style.top = "1px"; // writes `margin` out and reads it again
        box.style.color = "red";
        if (stored !== "") taken++;
        return box.style.margin === stored && box.style.top === "1px" && box.style.left === "2px";
      },
      { numTests: 4000, seed: 0x5ca9en },
    );
    expect(taken > 500).toBe(true);
  });

  it("LOW-1: display and visibility keywords are lower-cased, and others ignored", () => {
    const window = env();
    const box = connect(window, "div", { style: "display: NONE; visibility: HIDDEN" });
    const computed = window.getComputedStyle(box) as any;
    expect([computed.display, computed.visibility]).toEqual(["none", "hidden"]);
    box.setAttribute("style", "display: none; display: bogus; visibility: VISIBLE; visibility: nope");
    expect([computed.display, computed.visibility]).toEqual(["none", "visible"]);
    box.style.display = "nonsense";
    expect(box.style.display).toBe("none");
    box.style.display = "Flex";
    expect(box.style.display).toBe("flex");
    box.style.display = "var(--D)";
    expect(box.style.display).toBe("var(--D)");
    for (const wide of ["inherit", "initial", "unset", "revert", "revert-layer"]) {
      box.style.display = wide;
      expect([wide, computed.display]).toEqual([wide, "block"]);
    }
    box.style.display = "";
    expect(box.style.display).toBe("");
  });

  it("LOW-1: takes display written as two or three parts, and no escaped keyword", () => {
    const window = env();
    const box = connect(window, "div");
    const computed = window.getComputedStyle(box) as any;
    for (const [value, stored] of [
      ["block flow", "block flow"],
      ["INLINE  Flow-Root", "inline flow-root"],
      ["flex\tinline", "flex inline"],
      ["list-item block flow", "list-item block flow"],
      ["list-item inline", "list-item inline"],
      ["run-in", "run-in"],
    ]) {
      box.style.display = value;
      expect([value, box.style.display, computed.display]).toEqual([value, stored, stored]);
    }
    box.style.display = "none";
    for (const refused of ["block block", "flex grid", "block inline", "list-item flex", "list-item list-item", "block none", "n\\6fne", "\\6e one", "block \\66low"]) {
      box.style.display = refused;
      expect([refused, box.style.display]).toEqual([refused, "none"]);
    }
    box.setAttribute("style", "display: none; display: n\\6fne; display: bl\\ock flow");
    expect(computed.display).toBe("none");
    box.setAttribute("style", "visibility: hidden; visibility: visible hidden");
    expect(computed.visibility).toBe("hidden");
  });

  it("CWE-20: any value it takes reads back and changes no other property", () => {
    const pieces = ["a", " ", ";", ":", "!", "'", '"', "(", ")", "[", "]", "{", "}", "\\", "/", "*", "\n", "important"];
    const window = env();
    const box = connect(window, "div");
    assertProperty(
      Gen.bytes(0, 12),
      (bytes) => {
        const value = [...bytes].map((byte) => pieces[byte % pieces.length]).join("");
        box.setAttribute("style", "top: 1px; left: 2px");
        box.style.color = value;
        const written = box.getAttribute("style") as string;
        box.setAttribute("style", written); // parsed afresh
        const color = box.style.color as string;
        box.style.color = color;
        return box.style.top === "1px" && box.style.left === "2px" && box.style.color === color;
      },
      { numTests: 1500, seed: 0x57717en },
    );
  });

  it("CWE-1321: property names from Object.prototype are not properties", () => {
    const window = env();
    const box = connect(window, "div", { style: "__proto__: 1; constructor: 2; toString: 3; --__proto__: 4" });
    expect(["__proto__", "constructor", "toString"].map((n) => box.style.getPropertyValue(n))).toEqual(["", "", ""]);
    expect(box.style.getPropertyValue("--__proto__")).toBe("4");
  });

  it("CWE-400: limits declarations, value bytes and a task's work (negative controls)", () => {
    const window = env({ maxStyleDeclarations: 2, maxValueBytes: 64 });
    const box = connect(window, "div", { style: "--a: 1; --b: 2; --a: 3" });
    expect(box.style.getPropertyValue("--a")).toBe("3");
    expect(() => box.style.setProperty("--c", "1")).toThrow("maxStyleDeclarations");
    box.style.setProperty("--b", "9");
    box.setAttribute("style", "--a: 1; --b: 2; --c: 3");
    expect(() => box.style.getPropertyValue("--a")).toThrow("maxStyleDeclarations");
    box.setAttribute("style", "");
    expect(() => (box.style.color = "x".repeat(64))).toThrow("maxValueBytes");
    expect(box.getAttribute("style")).toBe("");

    const busy = env({ maxWorkPerTask: 2000 });
    const node = connect(busy, "div");
    let done = 0;
    let thrown: unknown = null;
    node.addEventListener("click", () => {
      try {
        for (; done < 1000; done++) node.style.color = `c${done}${"x".repeat(100)}`;
      } catch (error) {
        thrown = error;
      }
    });
    node.click();
    expect([(thrown as DomBudgetError).limit, done < 20]).toEqual(["maxWorkPerTask", true]);
  });

  it("reports what it serializes as work", () => {
    let work = 0;
    const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
    const element = window.document.createElement("div") as any;
    work = 0;
    element.style.color = "x".repeat(500);
    expect(work >= 500).toBe(true);
  });

  it("is on SVG elements too, and refuses other receivers and arguments", () => {
    const window = env();
    const svg = window.document.createElementNS(SVG_NAMESPACE, "svg") as any;
    svg.style.fill = "red";
    expect(svg.getAttribute("style")).toBe("fill: red;");
    const { style } = svg;
    for (const method of ["getPropertyValue", "setProperty"]) {
      expect(() => style[method].call({}, "color", "red")).toThrow(TypeError);
      expect(() => style[method]()).toThrow("an argument is required");
    }
    expect(() => style.setProperty("color")).toThrow(TypeError);
    expect(() => new (window.CSSStyleDeclaration as any)(null, {})).toThrow("Illegal constructor");
    expect(() => {
      (svg as any).style = "x";
    }).toThrow(TypeError);
  });

  it("refuses the hidden accessors on anything but an HTML element", () => {
    const window = env();
    const box = connect(window, "div");
    const accessor = Object.getOwnPropertyDescriptor(window.HTMLElement.prototype, "hidden")!;
    for (const victim of [{}, window.document.createElementNS(SVG_NAMESPACE, "g")]) {
      expect(() => accessor.get!.call(victim)).toThrow(TypeError);
      expect(() => accessor.set!.call(victim, true)).toThrow(TypeError);
      expect(() => accessor.set!.call(victim, false)).toThrow(TypeError);
    }
    accessor.set!.call(box, true);
    expect(accessor.get!.call(box)).toBe(true);
  });

  it("reads hidden from its attribute", () => {
    const window = env();
    const box = connect(window, "div");
    expect(box.hidden).toBe(false);
    box.hidden = true;
    expect([box.getAttribute("hidden"), box.hidden]).toEqual(["", true]);
    box.hidden = false;
    expect(box.hasAttribute("hidden")).toBe(false);
  });
});

describe("getComputedStyle", () => {
  it("gives inline values and the default table for display and visibility", () => {
    const window = env();
    const { getComputedStyle } = window;
    const table: [string, Record<string, string>, string][] = [
      ["div", {}, "block"],
      ["span", {}, "inline"],
      ["li", {}, "list-item"],
      ["input", {}, "inline-block"],
      ["td", {}, "table-cell"],
      ["style", {}, "none"],
      ["div", { hidden: "" }, "none"],
      ["div", { hidden: "", style: "display: flex" }, "flex"],
      ["span", { style: "display: none" }, "none"],
    ];
    for (const [tag, attributes, display] of table) {
      const found = getComputedStyle(connect(window, tag, attributes)) as any;
      expect([tag, found.display, found.getPropertyValue("display")]).toEqual([tag, display, display]);
    }
    const svg = window.document.createElementNS(SVG_NAMESPACE, "g");
    expect((getComputedStyle(svg) as any).display).toBe("inline");
  });

  it("inherits visibility, reads other properties only inline, and stays live", () => {
    const window = env();
    const outer = connect(window, "div", { style: "visibility: hidden; color: red" });
    const inner = outer.appendChild(window.document.createElement("p"));
    const found = window.getComputedStyle(inner) as any;
    expect([found.visibility, found.color]).toEqual(["hidden", ""]);
    inner.style.visibility = "visible";
    expect(found.visibility).toBe("visible");
    inner.style.visibility = "inherit";
    inner.style.opacity = "0";
    expect([found.visibility, found.opacity]).toEqual(["hidden", "0"]);
    outer.style.visibility = "collapse";
    expect(found.visibility).toBe("collapse");
    outer.removeAttribute("style");
    expect(found.visibility).toBe("visible");
  });

  it("knows nothing of a pseudo-element", () => {
    const window = env();
    const box = connect(window, "div", { style: "content: 'x'" });
    const before = window.getComputedStyle(box, "::before") as any;
    expect([before.content, before.display, before.getPropertyValue("content")]).toEqual(["", "", ""]);
    expect((window.getComputedStyle(box, null) as any).content).toBe("'x'");
    expect((window.getComputedStyle(box, "") as any).content).toBe("'x'");
  });

  it("is read-only", () => {
    const window = env();
    const box = connect(window, "div");
    const found = window.getComputedStyle(box) as any;
    for (const write of [() => (found.color = "red"), () => found.setProperty("color", "red")]) {
      let thrown: unknown;
      try {
        write();
      } catch (error) {
        thrown = error;
      }
      expect((thrown as DomError).name).toBe("NoModificationAllowedError");
    }
    expect(box.hasAttribute("style")).toBe(false);
  });

  it("CWE-843: takes only this environment's elements", () => {
    const window = env();
    const other = createDomEnvironment({ window: {} });
    for (const victim of [null, undefined, "div", {}, window.document, window.document.createTextNode("t")]) {
      expect(() => window.getComputedStyle(victim as never)).toThrow(TypeError);
    }
    expect(() => window.getComputedStyle(other.document.body!)).toThrow("WrongDocumentError");
  });
});
