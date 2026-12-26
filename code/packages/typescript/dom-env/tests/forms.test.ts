import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DomError } from "../src/index.js";
import type { Element, HTMLInputElement, HTMLOptionElement, HTMLSelectElement } from "../src/index.js";
import { env, nest, reporting } from "./support.js";

type Made = ReturnType<typeof env>;

/** An element with attributes, holding `children`. */
function make(window: Made, tag: string, attributes: Record<string, string> = {}, ...children: (Element | string)[]): any {
  const { document } = window;
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  for (const child of children) {
    element.appendChild(typeof child === "string" ? document.createTextNode(child) : child);
  }
  return element;
}

const connect = (window: Made, ...nodes: Element[]): void => {
  for (const node of nodes) window.document.body!.appendChild(node);
};

/**
 * React's `inputValueTracking`, as React writes it: read the descriptor from
 * the node's own class prototype, define one on the instance that calls
 * through, and keep the last value seen.
 */
function track(node: any, field: "value" | "checked"): { seen: string; detach(): void } | null {
  const descriptor = Object.getOwnPropertyDescriptor(node.constructor.prototype, field);
  if (
    Object.prototype.hasOwnProperty.call(node, field) ||
    descriptor === undefined ||
    typeof descriptor.get !== "function" ||
    typeof descriptor.set !== "function"
  ) {
    return null;
  }
  const { get, set } = descriptor;
  let current = "" + get.call(node);
  Object.defineProperty(node, field, {
    configurable: true,
    get() {
      return get.call(this);
    },
    set(value) {
      current = "" + value;
      set.call(this, value);
    },
  });
  Object.defineProperty(node, field, { enumerable: descriptor.enumerable });
  return {
    get seen() {
      return current;
    },
    detach() {
      delete node[field];
    },
  };
}

/** What React asks after an event: has the node moved since it was seen? */
const changed = (tracker: { seen: string }, node: any, field: "value" | "checked"): boolean =>
  "" + node[field] !== tracker.seen;

describe("React's value tracker", () => {
  const cases: [string, Record<string, string>, "value" | "checked", unknown][] = [
    ["input", { type: "text" }, "value", "typed"],
    ["input", { type: "number" }, "value", "12"],
    ["textarea", {}, "value", "typed"],
    ["select", {}, "value", "b"],
    ["input", { type: "checkbox" }, "checked", true],
    ["input", { type: "radio" }, "checked", true],
  ];

  it("installs on every tracked control and sees writes, but not the prototype's", () => {
    for (const [tag, attributes, field, next] of cases) {
      const window = env();
      const node = make(window, tag, attributes);
      if (tag === "select") {
        node.appendChild(make(window, "option", { value: "a" }));
        node.appendChild(make(window, "option", { value: "b" }));
      }
      connect(window, node);
      const tracker = track(node, field)!;
      expect(tracker === null).toBe(false);
      expect(changed(tracker, node, field)).toBe(false);

      // Through the instance: the tracker hears it, so React sees no change.
      const before = node[field];
      node[field] = next;
      expect(node[field]).toBe(next);
      expect(tracker.seen).toBe("" + next);
      node[field] = before;

      // As `fireEvent.change` does, past the tracker: now it differs.
      const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(node), field)!;
      own.set!.call(node, next);
      expect(changed(tracker, node, field)).toBe(true);
      tracker.detach();
      expect(Object.prototype.hasOwnProperty.call(node, field)).toBe(false);
      node[field] = next;
      expect(node[field]).toBe(next);
    }
  });

  it("needs the accessor on the immediate prototype (negative control)", () => {
    // A control class whose accessor sits one level up: React finds nothing
    // on `constructor.prototype` and never tracks it.
    class Base {
      get value(): string {
        return "";
      }
      set value(_: string) {}
    }
    class Control extends Base {}
    expect(track(new Control(), "value")).toBe(null);
    // And an instance field leaves nothing to redefine.
    expect(track({ value: "" }, "value")).toBe(null);
  });

  it("leaves a new control without own properties, and its prototype frozen", () => {
    const window = env();
    for (const tag of ["input", "textarea", "select", "option", "button"]) {
      const node = make(window, tag);
      expect(Object.getOwnPropertyNames(node).length).toBe(0);
      expect(Object.getPrototypeOf(node)).toBe(node.constructor.prototype);
      expect(Object.isFrozen(Object.getPrototypeOf(node))).toBe(true);
    }
  });
});

describe("input values", () => {
  it("follows the value attribute until set, then keeps its own", () => {
    const window = env();
    const input = make(window, "input", { value: "a" }) as HTMLInputElement;
    expect([input.value, input.defaultValue, input.type]).toEqual(["a", "a", "text"]);
    input.defaultValue = "b";
    expect(input.value).toBe("b");
    input.value = "typed";
    input.defaultValue = "c";
    expect([input.value, input.defaultValue, input.getAttribute("value")]).toEqual(["typed", "c", "c"]);
    input.value = null as unknown as string;
    expect(input.value).toBe("");
    input.value = 12 as unknown as string;
    expect(input.value).toBe("12");
  });

  it("has a value mode per type", () => {
    const window = env();
    const hidden = make(window, "input", { type: "hidden" });
    hidden.value = "h";
    expect([hidden.value, hidden.getAttribute("value")]).toEqual(["h", "h"]);
    const box = make(window, "input", { type: "CheckBox" });
    expect([box.type, box.value]).toEqual(["checkbox", "on"]);
    box.value = "yes";
    expect(box.getAttribute("value")).toBe("yes");
    const file = make(window, "input", { type: "file" });
    file.value = "";
    expect(file.value).toBe("");
    expect(() => (file.value = "/etc/passwd")).toThrow(DomError);
    expect(make(window, "input", { type: "constructor" }).type).toBe("text");
  });

  it("moves a set value into the attribute when the type stops keeping one", () => {
    const window = env();
    const input = make(window, "input");
    input.value = "kept";
    input.type = "password";
    expect(input.value).toBe("kept");
    input.type = "hidden";
    expect([input.value, input.getAttribute("value")]).toEqual(["kept", "kept"]);
    input.type = "text";
    input.value = "gone";
    input.type = "file";
    expect(input.getAttribute("value")).toBe("kept");
    input.type = "text";
    input.value = "";
    input.type = "checkbox";
    expect(input.getAttribute("value")).toBe("kept");
    input.type = "text"; // nothing was set since: still the attribute
    input.type = "submit";
  });

  it("sanitizes what it is given, by type", () => {
    const window = env();
    const clean = (type: string, value: string): string => {
      const input = make(window, "input", { type });
      input.value = value;
      return input.value;
    };
    const table: [string, string[], string[]][] = [
      ["number", ["0", "-1.5", ".5", "1e3", "2E-2", "1e+2"], ["", "a", "1.", "1e", "+1", " 1", "1e999", "-", "0x1", "."]],
      ["date", ["2024-02-29", "2000-02-29", "2023-04-30", "12000-01-31"], ["2023-02-29", "1900-02-29", "2023-04-31", "2023-13-01", "2023-1-01", "0000-01-01", "202-01-01", "2023-01-011", "2023/01/01", "2023-01/01"]],
      ["month", ["2024-12"], ["2024-00", "2024-12x", "2024"]],
      ["week", ["2020-W53", "2026-W53", "2024-W52"], ["2024-W53", "2024-W00", "2024-52", "2024-W1", "2024-W011", "x", "2024W01"]],
      ["time", ["00:00", "23:59:59", "12:30:00.5", "12:30:00.123"], ["24:00", "12:60", "12", "12:00:60", "12:00:00.", "12:00:00.1234", "12:00x", "12:00:00x1"]],
      ["color", ["#00ff00"], []],
    ];
    for (const [type, good, bad] of table) {
      for (const value of good) expect([type, clean(type, value)]).toEqual([type, value]);
      for (const value of bad) expect([type, value, clean(type, value)]).toEqual([type, value, ""]);
    }
    expect(clean("color", "#ABCDEF")).toBe("#abcdef");
    for (const value of ["red", "#12345", "#12345g", "1234567"]) expect(clean("color", value)).toBe("#000000");
    expect(clean("datetime-local", "2024-02-29 10:00")).toBe("2024-02-29T10:00");
    expect(clean("datetime-local", "2024-02-29T10:00")).toBe("2024-02-29T10:00");
    for (const value of ["2024-02-29", "T10:00", "2024-02-30T10:00", "2024-02-29T25:00"]) {
      expect(clean("datetime-local", value)).toBe("");
    }
    expect(clean("text", "a\r\nb\n")).toBe("ab");
    expect(clean("url", " \n http://a/ \t")).toBe("http://a/");
    expect(clean("email", "  a@b  ")).toBe("a@b");
  });

  it("keeps a range inside its limits and on a step", () => {
    const window = env();
    const range = (attributes: Record<string, string>, value: string): string => {
      const input = make(window, "input", { type: "range", ...attributes });
      input.value = value;
      return input.value;
    };
    expect(make(window, "input", { type: "range" }).value).toBe("50");
    expect(range({}, "250")).toBe("100");
    expect(range({}, "-5")).toBe("0");
    expect(range({}, "abc")).toBe("50");
    expect(range({ min: "10", max: "5" }, "7")).toBe("10");
    expect(range({ min: "0", max: "1", step: "0.1" }, "0.34")).toBe("0.3");
    expect(range({ min: "0", max: "10", step: "4" }, "10")).toBe("8");
    expect(range({ step: "any" }, "33.3")).toBe("33.3");
    expect(range({ step: "-2" }, "3.4")).toBe("3");
    expect(range({ step: "zzz", value: "0.5", max: "3" }, "2")).toBe("2.5");
    expect(range({ step: "1e-7", max: "1" }, "0.12345678")).toBe("0.1234568");
    const input = make(window, "input", { type: "range", min: "1", max: "9", step: "2" });
    expect([input.min, input.max, input.step]).toEqual(["1", "9", "2"]);
    input.min = "2";
    input.max = "8";
    input.step = "3";
    expect(input.value).toBe("5");
  });

  it("reflects its other attributes", () => {
    const window = env();
    const input = make(window, "input") as any;
    input.name = "n";
    input.disabled = true;
    input.multiple = true;
    input.type = "email";
    expect([input.name, input.disabled, input.multiple, input.type]).toEqual(["n", true, true, "email"]);
    input.disabled = false;
    input.multiple = false;
    expect([input.disabled, input.multiple]).toEqual([false, false]);
    input.defaultChecked = true;
    expect([input.checked, input.defaultChecked, input.getAttribute("checked")]).toEqual([true, true, ""]);
    input.defaultChecked = false;
    expect(input.checked).toBe(false);
    input.checked = false;
    input.defaultChecked = true; // dirty: the attribute no longer moves it
    expect(input.checked).toBe(false);
  });
});

describe("textarea", () => {
  it("takes its default from its text and its value from script", () => {
    const window = env();
    const area = make(window, "textarea", {}, "a\r\nb") as any;
    expect([area.value, area.defaultValue, area.type]).toEqual(["a\nb", "a\r\nb", "textarea"]);
    area.appendChild(make(window, "b", {}, "not counted"));
    expect(area.defaultValue).toBe("a\r\nb");
    area.defaultValue = "new";
    expect([area.value, area.textContent]).toEqual(["new", "new"]);
    area.value = "x\ry";
    area.defaultValue = "later";
    expect([area.value, area.defaultValue]).toEqual(["x\ny", "later"]);
    area.value = null;
    expect(area.value).toBe("");
    area.name = "n";
    area.disabled = true;
    expect([area.name, area.disabled, area.form]).toEqual(["n", true, null]);
  });
});

describe("select and option", () => {
  const picker = (window: Made, attributes: Record<string, string> = {}): [any, any[]] => {
    const options = [
      make(window, "option", { value: "a" }, "A"),
      make(window, "option", {}, "  B \n bee "),
      make(window, "option", { value: "c" }, "C"),
    ];
    return [make(window, "select", attributes, ...options), options];
  };

  it("selects the first enabled option of a drop-down", () => {
    const window = env();
    const [select, [a, b]] = picker(window);
    expect([select.value, select.type, select.options.length]).toEqual(["a", "select-one", 3]);
    expect([a.selected, b.selected, b.value, b.defaultSelected]).toEqual([true, false, "B bee", false]);
    const disabled = make(window, "select", {}, make(window, "option", { disabled: "" }), make(window, "optgroup", { disabled: "" }, make(window, "option")), make(window, "option", { value: "z" }));
    expect(disabled.value).toBe("z");
    expect(make(window, "select", { size: "3" }, make(window, "option")).value).toBe("");
    expect(make(window, "select", { multiple: "" }, make(window, "option")).value).toBe("");
    expect(make(window, "select").value).toBe("");
  });

  it("keeps one selected through the value and selected setters", () => {
    const window = env();
    const [select, [a, b, c]] = picker(window);
    connect(window, select);
    select.value = "c";
    expect([a.selected, b.selected, c.selected, select.value]).toEqual([false, false, true, "c"]);
    b.selected = true;
    expect([c.selected, select.value]).toEqual([false, "B bee"]);
    select.value = "no such";
    expect([select.value, a.selected, b.selected, c.selected]).toEqual(["", false, false, false]);
    select.value = "c";
    c.selected = false; // a drop-down falls back to the first
    expect(select.value).toBe("a");
    const loose = make(window, "option", { value: "q" });
    loose.selected = true;
    expect(loose.selected).toBe(true);
  });

  it("settles as options come, go and are marked selected", () => {
    const window = env();
    const [select, [a, b, c]] = picker(window);
    const d = make(window, "option", { value: "d", selected: "" });
    const e = make(window, "option", { value: "e", selected: "" });
    const group = make(window, "optgroup", { label: "g" }, d, e);
    select.appendChild(group);
    expect([select.value, a.selected, d.selected, e.selected]).toEqual(["e", false, false, true]);
    group.removeChild(e);
    expect(select.value).toBe("a");
    group.appendChild(e);
    expect(select.value).toBe("e");
    select.removeChild(group);
    expect(select.value).toBe("a");
    select.removeChild(a);
    expect(select.value).toBe("B bee");
    select.insertBefore(b, null); // a move
    expect(select.options.length).toBe(2);
    c.setAttribute("selected", "");
    expect([select.value, c.defaultSelected]).toEqual(["c", true]);
    c.removeAttribute("selected"); // the drop-down takes its first: still c
    expect(select.value).toBe("c");
    b.defaultSelected = true;
    b.defaultSelected = false;
    expect(select.value).toBe("c");
    b.selected = true;
    b.setAttribute("selected", ""); // dirty: ignored
    expect(select.value).toBe("B bee");
    group.appendChild(make(window, "option", { selected: "" })); // the group is loose
    expect(group.childNodes.length).toBe(3);
    select.appendChild(make(window, "span"));
    const inner = make(window, "optgroup");
    select.appendChild(inner);
    inner.appendChild(make(window, "span"));
    inner.removeChild(inner.firstChild);
    expect(select.options.length).toBe(2);
  });

  it("holds several when multiple, and rereads when that changes", () => {
    const window = env();
    const [select, [a, b, c]] = picker(window, { multiple: "" });
    a.selected = true;
    c.selected = true;
    expect([a.selected, b.selected, c.selected, select.value, select.type]).toEqual([true, false, true, "a", "select-multiple"]);
    select.value = "c";
    expect([a.selected, c.selected]).toEqual([false, true]);
    a.selected = true;
    select.multiple = false;
    expect([a.selected, c.selected, select.multiple]).toEqual([false, true, false]);
    select.multiple = true;
    a.selected = true;
    select.appendChild(make(window, "option", { selected: "" }));
    expect([a.selected, c.selected]).toEqual([true, true]);
    select.setAttribute("size", "4");
  });

  it("reflects, and gives its options a form", () => {
    const window = env();
    const [select, [a]] = picker(window);
    const form = make(window, "form", { name: "f" }, select);
    expect([a.form, select.form, form.name]).toEqual([form, form, "f"]);
    expect(make(window, "option").form).toBe(null);
    select.name = "n";
    select.disabled = true;
    a.disabled = true;
    a.value = "z";
    a.defaultSelected = true;
    form.name = "g";
    expect([select.name, select.disabled, a.disabled, a.value, a.defaultSelected, form.name]).toEqual(["n", true, true, "z", true, "g"]);
    const list = select.options;
    expect(select.options).toBe(list);
    expect([list.length, list[0] === a, list.item(0) === a]).toEqual([3, true, true]);
    select.appendChild(make(window, "option"));
    expect(list.length).toBe(4);
    select.removeChild(select.lastChild);
    expect([...select.options].length).toBe(3);
  });
});

describe("buttons", () => {
  it("reflect their attributes", () => {
    const window = env();
    const button = make(window, "button") as any;
    expect([button.type, button.value, button.name, button.disabled, button.form]).toEqual(["submit", "", "", false, null]);
    button.type = "RESET";
    button.value = "v";
    button.name = "n";
    button.disabled = true;
    expect([button.type, button.value, button.name, button.disabled]).toEqual(["reset", "v", "n", true]);
    button.type = "other";
    expect(button.type).toBe("submit");
    button.type = "button";
    expect(button.type).toBe("button");
  });
});

describe("form owners", () => {
  it("are named by form=id when connected, else by ancestry", () => {
    const window = env();
    const input = make(window, "input", { form: "far" });
    const near = make(window, "form", {}, input);
    expect(input.form).toBe(near); // not connected: the attribute is not read
    const far = make(window, "form", { id: "far" });
    connect(window, near, far);
    expect(input.form).toBe(far);
    input.setAttribute("form", "nothing");
    expect(input.form).toBe(null);
    input.setAttribute("form", "plain");
    connect(window, make(window, "div", { id: "plain" }));
    expect(input.form).toBe(null);
    input.removeAttribute("form");
    expect(input.form).toBe(near);
  });

  it("decide what a submit button submits", () => {
    const window = env();
    const submitted: unknown[] = [];
    const form = make(window, "form", { id: "f" });
    const button = make(window, "button", { form: "f" });
    form.addEventListener("submit", (event: any) => {
      event.preventDefault();
      submitted.push(event.submitter);
    });
    connect(window, form, button);
    button.click();
    expect(submitted).toEqual([button]);
  });
});

describe("radio groups", () => {
  const radio = (window: Made, attributes: Record<string, string> = {}): any =>
    make(window, "input", { type: "radio", name: "g", ...attributes });

  it("settle on insertion, on attributes and on the setter", () => {
    const window = env();
    const first = radio(window, { checked: "" });
    const second = radio(window, { checked: "" });
    connect(window, first);
    connect(window, second);
    expect([first.checked, second.checked, first.defaultChecked]).toEqual([false, true, true]);
    const pair = make(window, "div", {}, radio(window, { checked: "" }), radio(window, { checked: "" }));
    connect(window, pair);
    const [third, fourth] = [pair.firstChild, pair.lastChild];
    expect([second.checked, third.checked, fourth.checked]).toEqual([false, false, true]);
    first.checked = true;
    expect(fourth.checked).toBe(false);
    second.setAttribute("name", "other");
    second.checked = true;
    expect(first.checked).toBe(true);
    second.name = "g";
    expect([first.checked, second.checked]).toEqual([false, true]);
    const box = make(window, "input", { name: "g", checked: "" });
    connect(window, box);
    expect(second.checked).toBe(true);
    box.type = "radio";
    expect([second.checked, box.checked]).toEqual([false, true]);
  });

  it("are per form, and nameless radios are alone", () => {
    const window = env();
    const outside = radio(window, { checked: "" });
    const inside = radio(window, { checked: "" });
    const form = make(window, "form", { id: "f" });
    connect(window, outside, form);
    form.appendChild(inside);
    expect([outside.checked, inside.checked]).toEqual([true, true]);
    outside.setAttribute("form", "f");
    expect([outside.checked, inside.checked]).toEqual([true, false]);
    const nameless = [radio(window, { name: "", checked: "" }), radio(window, { name: "", checked: "" })];
    connect(window, ...nameless);
    expect(nameless.map((one) => one.checked)).toEqual([true, true]);
  });

  it("are given back when a click is cancelled", () => {
    const window = env();
    const first = radio(window, { checked: "" });
    const second = radio(window);
    connect(window, first, second);
    second.addEventListener("click", (event: any) => event.preventDefault());
    second.click();
    expect([first.checked, second.checked]).toEqual([true, false]);
    second.setAttribute("checked", ""); // not dirty before the click, nor after
    expect([first.checked, second.checked]).toEqual([false, true]);
  });
});

describe("odd corners", () => {
  it("resets an untouched textarea, and settles beside a nameless radio", () => {
    const window = env();
    const form = make(window, "form", {}, make(window, "textarea", {}, "t"));
    const nameless = make(window, "input", { type: "radio", checked: "" });
    connect(window, form, nameless, make(window, "input", { type: "radio", name: "n", checked: "" }));
    form.reset();
    expect([form.firstChild!.textContent, nameless.checked]).toEqual(["t", true]);
  });

  it("disables everything in a disabled fieldset that has no legend", () => {
    const window = env();
    const box = make(window, "input", { type: "checkbox" });
    connect(window, make(window, "fieldset", { disabled: "" }, make(window, "p"), box));
    box.click();
    expect(box.checked).toBe(false);
  });
});

describe("internal reads", () => {
  it("do not go through accessors a page redefined", () => {
    const window = env();
    const input = make(window, "input", { name: "i", value: "real" });
    const area = make(window, "textarea", { name: "a" }, "real");
    const option = make(window, "option", {}, make(window, "b", {}, "real"));
    const select = make(window, "select", { name: "s" }, option);
    const form = make(window, "form", {}, input, area, select);
    for (const node of [input, area, option, select]) {
      Object.defineProperty(node, "value", { configurable: true, get: () => "forged" });
    }
    expect([...new window.FormData(form)]).toEqual([["i", "real"], ["a", "real"], ["s", "real"]]);
  });

  it("cleans a set value for good when the type changes", () => {
    const window = env();
    const input = make(window, "input");
    input.value = "abc";
    input.type = "number";
    input.type = "text";
    expect(input.value).toBe("");
  });
});

describe("labels", () => {
  it("are those naming the control or wrapping it", () => {
    const window = env();
    const input = make(window, "input", { id: "who" });
    const named = make(window, "label", { for: "who" });
    const wrapping = make(window, "label", {}, "Name", input);
    const other = make(window, "label", { for: "else" });
    connect(window, named, wrapping, other);
    expect([...input.labels]).toEqual([named, wrapping]);
    for (const tag of ["button", "textarea", "select"]) {
      const control = make(window, tag);
      const label = make(window, "label", {}, control);
      expect([...control.labels]).toEqual([label]);
    }
    input.type = "hidden";
    expect(input.labels).toBe(null);
    // A second element with the same id is not the one `for` means.
    const twin = make(window, "input", { id: "who" });
    connect(window, twin);
    expect(twin.labels.length).toBe(0);
  });

  it("pass a click to their control", () => {
    const window = env();
    const box = make(window, "input", { type: "checkbox" });
    const label = make(window, "label", {}, "on", box);
    connect(window, label);
    label.click();
    expect(box.checked).toBe(true);
    const empty = make(window, "label", { for: "" });
    const missing = make(window, "label", { for: "nothing" });
    connect(window, empty, missing);
    empty.click();
    missing.click();
  });
});

describe("click()", () => {
  it("dispatches one synthetic click with its default action", () => {
    const window = env();
    const box = make(window, "input", { type: "checkbox" });
    const seen: unknown[] = [];
    box.addEventListener("click", (event: any) => {
      seen.push([event.bubbles, event.cancelable, event.composed, event.isTrusted, event.detail]);
      box.click(); // already being clicked: ignored
    });
    connect(window, box);
    box.click();
    expect([box.checked, seen]).toEqual([true, [[true, true, true, false, 0]]]);
    box.disabled = true;
    box.click();
    expect(seen.length).toBe(1);
  });

  it("reports a listener's error and stays usable", () => {
    const { errors, ...window } = reporting();
    const button = make(window, "button");
    button.addEventListener("click", () => {
      throw new Error("boom");
    });
    button.click();
    button.click();
    expect(errors.length).toBe(2);
  });

  it("is only on HTML elements", () => {
    const { document } = env();
    const circle = document.createElementNS("http://www.w3.org/2000/svg", "circle");
    expect("click" in circle).toBe(false);
  });
});

describe("form.reset", () => {
  it("restores every control the form owns, unless cancelled", () => {
    const window = env();
    const form = make(window, "form", { id: "f" });
    const input = make(window, "input", { value: "d" });
    const area = make(window, "textarea", {}, "t");
    const box = make(window, "input", { type: "checkbox", checked: "" });
    const one = make(window, "input", { type: "radio", name: "r", checked: "" });
    const two = make(window, "input", { type: "radio", name: "r" });
    const a = make(window, "option", { value: "a" });
    const b = make(window, "option", { value: "b", selected: "" });
    const select = make(window, "select", {}, a, b);
    const away = make(window, "input", { form: "f", value: "far" });
    const foreign = make(window, "input", { value: "keep" });
    for (const child of [input, area, box, one, two, select]) form.appendChild(child);
    connect(window, form, away, foreign);
    const dirty = (): void => {
      input.value = "x";
      area.value = "y";
      box.checked = false;
      two.checked = true;
      select.value = "a";
      away.value = "z";
      foreign.value = "w";
    };
    const state = (): unknown[] => [input.value, area.value, box.checked, one.checked, two.checked, select.value, away.value, foreign.value];
    dirty();
    const cancel = (event: any): void => event.preventDefault();
    form.addEventListener("reset", cancel);
    form.reset();
    expect(state()).toEqual(["x", "y", false, false, true, "a", "z", "w"]);
    form.removeEventListener("reset", cancel);
    form.reset();
    expect(state()).toEqual(["d", "t", true, true, false, "b", "far", "w"]);
    // Nothing is dirty afterwards: the defaults move the values again.
    input.defaultValue = "n";
    b.defaultSelected = false;
    a.defaultSelected = true;
    expect([input.value, select.value]).toEqual(["n", "a"]);
  });
});

describe("FormData", () => {
  const sample = (window: Made & { FormData?: any }): any => {
    const form = make(window, "form", { id: "f" });
    const add = (tag: string, attributes: Record<string, string>, ...children: any[]): any =>
      form.appendChild(make(window, tag, attributes, ...children));
    add("input", { name: "text", value: "1" });
    add("input", { name: "off", value: "1", disabled: "" });
    add("input", { value: "nameless" });
    add("input", { name: "box", type: "checkbox" });
    add("input", { name: "on", type: "checkbox", checked: "" });
    add("input", { name: "file", type: "file" });
    add("input", { name: "secret", type: "hidden", value: "h" });
    add("textarea", { name: "area" }, "t");
    add("select", { name: "pick", multiple: "" },
      make(window, "option", { selected: "" }, "x"),
      make(window, "option", { selected: "", disabled: "" }, "no"),
      make(window, "optgroup", { disabled: "" }, make(window, "option", { selected: "" }, "no")),
      make(window, "option", {}, "unpicked"),
      make(window, "option", { selected: "" }, "y"));
    add("button", { name: "go", value: "G" });
    add("button", { name: "plain", type: "button" });
    add("input", { name: "send", type: "submit", value: "S" });
    add("input", { type: "image", name: "map" });
    add("input", { type: "image" });
    add("span", { name: "not" });
    return form;
  };

  it("reads a form in tree order, and only its submitter among buttons", () => {
    const window = env();
    const form = sample(window);
    const data = new window.FormData(form);
    expect([...data]).toEqual([["text", "1"], ["on", "on"], ["secret", "h"], ["area", "t"], ["pick", "x"], ["pick", "y"]]);
    const [go, send, map, bare] = ["go", "send", "map"].map((name) => [...form.childNodes].find((c: any) => c.name === name)).concat(form.childNodes.item(13));
    expect(new window.FormData(form, go as any).get("go")).toBe("G");
    expect(new window.FormData(form, send as any).get("send")).toBe("S");
    expect([...new window.FormData(form, map as any).keys()].filter((k) => k.startsWith("map"))).toEqual(["map.x", "map.y"]);
    expect([...new window.FormData(form, bare as any).keys()].filter((k) => k === "x" || k === "y")).toEqual(["x", "y"]);
  });

  it("refuses what is not a submitter of the form, or not a form", () => {
    const window = env();
    const form = sample(window);
    for (const submitter of [make(window, "button"), form.firstChild, form.childNodes.item(10)]) {
      expect(() => new window.FormData(form, submitter as any)).toThrow(TypeError);
    }
    for (const other of [make(window, "div"), {}, null, "form"]) {
      expect(() => new window.FormData(other as any)).toThrow(TypeError);
    }
  });

  it("is an ordered multimap", () => {
    const window = env();
    const data = new window.FormData();
    data.append("a", "1");
    data.append("b", "2");
    data.append("a", "3");
    expect([data.get("a"), data.getAll("a"), data.has("b"), data.get("z")]).toEqual(["1", ["1", "3"], true, null]);
    data.set("a", "4");
    data.set("c", "5");
    expect([...data.entries()]).toEqual([["a", "4"], ["b", "2"], ["c", "5"]]);
    data.delete("b");
    const seen: unknown[] = [];
    data.forEach(function (this: unknown, value, name, self) {
      seen.push([this, name, value, self === data]);
    }, "me");
    expect(seen.length).toBe(2);
    expect([...data.values()]).toEqual(["4", "5"]);
  });
});
