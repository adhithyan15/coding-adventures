// BR05 §4, the "Attributes and class" row.
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DomError, SVG_NAMESPACE } from "../src/index.js";
import { env } from "./support.js";

describe("attributes", () => {
  it("sets, reads, overwrites and removes", () => {
    const { document } = env();
    const div = document.createElement("div");
    expect(div.getAttribute("title")).toBeNull();
    expect(div.hasAttribute("title")).toBe(false);
    expect(div.getAttributeNode("title")).toBeNull();
    div.setAttribute("Title", "a");
    const node = div.getAttributeNode("TITLE")!;
    expect([node.name, node.value]).toEqual(["title", "a"]);
    div.setAttribute("title", "b");
    expect(div.getAttributeNode("title")).toBe(node);
    expect(node.value).toBe("b");
    expect(div.hasAttribute("tItLe")).toBe(true);
    div.removeAttribute("TITLE");
    div.removeAttribute("never-there");
    expect(div.hasAttribute("title")).toBe(false);
    expect(div.attributes.length).toBe(0);
  });

  it("stores any value as a string", () => {
    const { document } = env();
    const div = document.createElement("div");
    const set = div.setAttribute.bind(div) as (name: string, value: unknown) => void;
    set("data-n", 3);
    set("data-b", false);
    set("data-u", undefined);
    expect([div.getAttribute("data-n"), div.getAttribute("data-b"), div.getAttribute("data-u")]).toEqual([
      "3",
      "false",
      "undefined",
    ]);
    expect(() => set("data-s", Symbol("s"))).toThrow(TypeError);
  });

  it("keeps SVG attribute case", () => {
    const { document } = env();
    const svg = document.createElementNS(SVG_NAMESPACE, "svg");
    svg.setAttribute("viewBox", "0 0 1 1");
    expect(svg.getAttribute("viewBox")).toBe("0 0 1 1");
    expect(svg.getAttribute("viewbox")).toBeNull();
  });

  it("has a live, ordered attributes list", () => {
    const { document } = env();
    const div = document.createElement("div");
    const list = div.attributes;
    expect(list.length).toBe(0);
    div.setAttribute("b", "1");
    div.setAttribute("a", "2");
    expect(div.attributes).toBe(list);
    expect([...list].map((attr) => `${attr.name}=${attr.value}`)).toEqual(["b=1", "a=2"]);
    expect(list[1].name).toBe("a");
    expect(list.item(2)).toBeNull();
    div.removeAttribute("b");
    expect(list[0].name).toBe("a");
    expect(list.length).toBe(1);
  });

  it("reflects id and className", () => {
    const { document } = env();
    const div = document.createElement("div");
    expect([div.id, div.className]).toEqual(["", ""]);
    div.id = "x";
    div.className = "a b";
    expect([div.getAttribute("id"), div.getAttribute("class")]).toEqual(["x", "a b"]);
    div.setAttribute("class", "c");
    expect(div.className).toBe("c");
  });
});

describe("classList", () => {
  it("is the class attribute seen as a set", () => {
    const { document } = env();
    const div = document.createElement("div");
    const list = div.classList;
    expect(div.classList).toBe(list);
    expect([list.length, list.value, list.contains("a")]).toEqual([0, "", false]);
    list.remove("a"); // does not create an empty class attribute
    expect(div.hasAttribute("class")).toBe(false);
    div.className = " a\tb\n\f\r a ";
    expect([...list]).toEqual(["a", "b"]);
    expect([list[1], list.item(1), list[2], list.item(2)]).toEqual(["b", "b", undefined, null]);
    list.add("c", "a", "d");
    expect(div.className).toBe("a b c d");
    list.remove("a", "c", "zz");
    expect(div.className).toBe("b d");
    expect(list.toString()).toBe("b d");
    list.value = "q";
    expect(div.className).toBe("q");
    list.remove("q");
    expect(div.getAttribute("class")).toBe("");
  });

  it("is live while being iterated, and empty without a class", () => {
    const { document } = env();
    const div = document.createElement("div");
    expect([...div.classList]).toEqual([]);
    div.className = "a";
    const seen: string[] = [];
    for (const name of div.classList) {
      seen.push(name);
      if (name !== "c") div.classList.add(name === "a" ? "b" : "c");
    }
    expect(seen).toEqual(["a", "b", "c"]);
    const thisArg = {};
    div.classList.forEach(function (this: unknown, name, index, list) {
      expect([this === thisArg, list === div.classList, list[index]]).toEqual([true, true, name]);
    }, thisArg);
  });

  it("toggles and replaces", () => {
    const { document } = env();
    const { classList } = document.createElement("div");
    expect(classList.toggle("on")).toBe(true);
    expect(classList.toggle("on")).toBe(false);
    expect(classList.toggle("on", false)).toBe(false);
    expect(classList.toggle("on", true)).toBe(true);
    expect(classList.toggle("on", true)).toBe(true);
    expect(classList.replace("off", "x")).toBe(false);
    classList.add("x");
    expect(classList.replace("on", "x")).toBe(true);
    expect([...classList]).toEqual(["x"]);
  });

  it("refuses an empty or spaced token and changes nothing (CWE-20)", () => {
    const { document } = env();
    const div = document.createElement("div");
    div.className = "keep";
    for (const bad of ["", "a b", "a\nb"]) {
      expect(() => div.classList.add("ok", bad)).toThrow(DomError);
      expect(() => div.classList.toggle(bad)).toThrow(DomError);
      expect(() => div.classList.replace("keep", bad)).toThrow(DomError);
    }
    expect(div.className).toBe("keep");
  });
});
