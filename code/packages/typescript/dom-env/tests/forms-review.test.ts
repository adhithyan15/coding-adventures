/**
 * Findings of the slice 4 security review, each with the input that showed it.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError } from "../src/index.js";
import type { DomEnvBudget } from "../src/index.js";
import { env } from "./support.js";

type Made = ReturnType<typeof env>;

function make(window: Made, tag: string, attributes: Record<string, string> = {}, ...children: any[]): any {
  const { document } = window;
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  for (const child of children) {
    element.appendChild(typeof child === "string" ? document.createTextNode(child) : child);
  }
  return element;
}

const connect = (window: Made, node: any): any => window.document.body!.appendChild(node);

/** The bytes still free in the document's tree, found by trying. */
function free(window: Made, max: number): number {
  const probe = connect(window, window.document.createTextNode(""));
  let low = 0;
  let high = max;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    try {
      probe.data = "x".repeat(middle);
      low = middle;
    } catch {
      high = middle - 1;
    }
  }
  window.document.body!.removeChild(probe);
  return low;
}

/** A value whose `toString` first does `inner`. */
const sneaky = (inner: () => void, text: string): any => ({
  toString() {
    inner();
    return text;
  },
});

const MAX = 5000;

describe("M-1: a setter reads the old value after coercing the new one (CWE-367)", () => {
  const big = "x".repeat(1000);

  it("cannot drift the tree's count below what is stored", () => {
    const window = env({ maxTreeBytes: 2000 });
    const inputs = Array.from({ length: 22 }, () => connect(window, make(window, "input")));
    let stored = 0;
    for (const input of inputs) {
      try {
        input.value = big;
        input.value = sneaky(() => (input.value = ""), big);
      } catch (error) {
        expect(error instanceof DomBudgetError).toBe(true);
      }
      stored += input.value.length;
    }
    // 22,000 with the old value read before `toString` ran.
    expect(stored).toBe(2000);
  });

  it("leaves no charge behind for an empty value", () => {
    for (const tag of ["input", "textarea"]) {
      const window = env({ maxTreeBytes: MAX });
      const control = connect(window, make(window, tag));
      const before = free(window, MAX);
      control.value = sneaky(() => (control.value = big), "");
      expect([control.value, free(window, MAX)]).toEqual(["", before]);
    }
  });

  const options = (window: Made, tag: string): any => {
    const node = connect(window, make(window, tag));
    if (tag === "select") node.appendChild(make(window, "option", { value: "a" }));
    return node;
  };

  const setters: [string, string][] = [
    ["input", "value"],
    ["input", "defaultValue"],
    ["input", "name"],
    ["input", "type"],
    ["input", "min"],
    ["input", "max"],
    ["input", "step"],
    ["textarea", "value"],
    ["textarea", "defaultValue"],
    ["textarea", "name"],
    ["select", "value"],
    ["select", "name"],
    ["option", "value"],
    ["button", "value"],
    ["button", "type"],
    ["button", "name"],
    ["form", "name"],
    ["div", "textContent"],
  ];

  it("counts every string setter right when `toString` sets the same property", () => {
    for (const [tag, property] of setters) {
      for (const [inner, outer] of [
        [big, "a"],
        ["a", big],
        [big, ""],
      ]) {
        const used = (hostile: boolean): [string, number] => {
          const window = env({ maxTreeBytes: MAX });
          const node = options(window, tag);
          node[property] = "start";
          if (hostile) node[property] = sneaky(() => (node[property] = inner), outer);
          else {
            node[property] = inner;
            node[property] = outer;
          }
          return [`${node[property]}`, free(window, MAX)];
        };
        expect([tag, property, ...used(true)]).toEqual([tag, property, ...used(false)]);
      }
    }
  });

  it("never asks a boolean setter's argument for a string", () => {
    let asked = 0;
    const hostile = sneaky(() => asked++, "");
    const window = env();
    for (const [tag, property] of [
      ["input", "checked"],
      ["input", "defaultChecked"],
      ["input", "disabled"],
      ["input", "multiple"],
      ["option", "selected"],
      ["option", "defaultSelected"],
      ["option", "disabled"],
      ["select", "multiple"],
    ]) {
      const node = connect(window, make(window, tag));
      node[property] = hostile;
      expect(node[property]).toBe(true);
    }
    expect(asked).toBe(0);
  });

  it("reads a FormData's list after coercing its arguments", () => {
    const window = env();
    const data = new window.FormData();
    data.append("a", "1");
    data.append("b", "2");
    data.set("b", sneaky(() => data.delete("a"), "3"));
    expect([...data]).toEqual([["b", "3"]]);
    data.append(sneaky(() => data.append("c", "4"), "d"), "5");
    data.delete(sneaky(() => data.append("e", "6"), "e"));
    expect([...data.keys()]).toEqual(["b", "c", "d"]);
  });
});

/** An environment whose meter adds up the work reported to it. */
function counted(budget: Partial<DomEnvBudget> = {}): Made & { work(): number; fail: (on: boolean) => void } {
  let work = 0;
  let failing = false;
  const meter = {
    step: (amount: number): void => {
      work += amount;
      if (failing) throw new Error("meter");
    },
  };
  const made = createDomEnvironment({ window: {}, meter, budget });
  return { ...made, work: () => work, fail: (on: boolean) => (failing = on) };
}

const radio = (window: Made, name: string, attributes: Record<string, string> = {}): any =>
  make(window, "input", { type: "radio", name, ...attributes });

describe("L-1: radio groups are found through an index (CWE-407)", () => {
  /** Work to insert `n` checked radios, then check each again by script. */
  function cost(n: number, one: (window: Made, i: number) => any): number {
    const window = counted();
    const radios: any[] = [];
    for (let i = 0; i < n; i++) radios.push(one(window, i));
    for (const each of radios) each.checked = true;
    expect(radios.every((each) => each.checked)).toBe(true);
    return window.work();
  }

  const shapes: [string, (window: Made, i: number) => any][] = [
    ["distinct names", (window, i) => connect(window, radio(window, `g${i}`, { checked: "" }))],
    [
      "one name in distinct forms",
      (window, i) => {
        const form = connect(window, make(window, "form"));
        return form.appendChild(radio(window, "g", { checked: "" }));
      },
    ],
    ["distinct names with a form attribute", (window, i) => connect(window, radio(window, `g${i}`, { form: "f", checked: "" }))],
  ];

  it("inserts n radios of distinct groups in linear work", () => {
    for (const [shape, one] of shapes) {
      const [small, large] = [cost(200, one), cost(800, one)];
      expect([shape, large <= small * 4 + 100, large < 800 * 20]).toEqual([shape, true, true]);
    }
  });

  it("is a negative control: a form lookup that needs the tree shows up", () => {
    // Every radio shares a name and names a form that must be looked up.
    const quadratic = (window: Made, i: number): any => connect(window, radio(window, "g", { form: `f${i}` }));
    const window = counted();
    const radios = Array.from({ length: 100 }, (_, i) => quadratic(window, i));
    for (const each of radios) each.checked = true;
    expect(window.work() > 100 * 100).toBe(true);
  });

  it("follows radios through moves, renames, forms and removal", () => {
    const window = env();
    const form = connect(window, make(window, "form", { id: "f" }));
    const [a, b, c] = ["a", "b", "c"].map(() => radio(window, "g"));
    form.appendChild(a);
    a.checked = true;
    connect(window, b);
    b.checked = true;
    expect([a.checked, b.checked]).toEqual([true, true]);
    b.setAttribute("form", "f"); // now of a's group, and the newer
    expect([a.checked, b.checked]).toEqual([false, true]);
    a.checked = true; // a floating rival
    expect(b.checked).toBe(false);
    b.checked = true; // a floating radio with a rival in the form
    expect(a.checked).toBe(false);
    b.removeAttribute("form");
    a.checked = true;
    expect(b.checked).toBe(true);
    form.appendChild(b);
    expect([a.checked, b.checked]).toEqual([false, true]);
    window.document.body!.removeChild(form); // the index moves with the tree
    form.appendChild(c);
    c.checked = true;
    expect(b.checked).toBe(false);
    connect(window, form);
    b.checked = true;
    form.removeChild(b);
    c.checked = true;
    expect([b.checked, c.checked]).toEqual([true, true]);
    b.name = "other";
    b.name = "g";
    form.appendChild(b);
    expect([b.checked, c.checked]).toEqual([true, false]);
    b.type = "checkbox";
    c.checked = true;
    expect([b.checked, c.checked]).toEqual([true, true]);
  });

  it("looks up a form for a floating radio only when it has a rival", () => {
    const window = env();
    const floating = [radio(window, "g", { form: "x" }), radio(window, "g", { form: "x" })];
    for (const each of floating) connect(window, each);
    floating[0].checked = true;
    floating[0].checked = true;
    floating[1].checked = true;
    expect(floating[0].checked).toBe(false);
  });
});

describe("L-2: joined text is within the output limit (CWE-400, CWE-770)", () => {
  const budget = { maxTextOutputBytes: 10 };

  it("refuses a textarea or option larger than textContent would give", () => {
    const window = env(budget);
    const area = connect(window, make(window, "textarea", {}, "123456", "78901"));
    const option = make(window, "option", {}, "123456", make(window, "b", {}, "78901"));
    const select = connect(window, make(window, "select", { name: "s" }, option));
    const form = connect(window, make(window, "form", {}, make(window, "textarea", { name: "t" }, "123456", "78901")));
    for (const read of [
      () => area.textContent,
      () => area.value,
      () => area.defaultValue,
      () => option.value,
      () => select.value,
      () => (select.value = "x"),
      () => new window.FormData(form),
    ]) {
      expect(read).toThrow("maxTextOutputBytes");
    }
    // Negative control: exactly the limit is allowed.
    area.removeChild(area.lastChild);
    area.appendChild(window.document.createTextNode("7890"));
    expect(area.value).toBe("1234567890");
  });
});

describe("L-3: labels are found in one pass (CWE-407)", () => {
  function nested(depth: number): { window: Made & { work(): number }; control: any; made: any[] } {
    const window = counted();
    const control = make(window, "input");
    const made: any[] = [];
    let at = control;
    for (let i = 0; i < depth; i++) {
      at = make(window, "label", {}, make(window, "span", {}, "text"), at);
      made.unshift(at);
    }
    connect(window, at);
    return { window, control, made };
  }

  it("does work proportional to the tree, however deep the nesting", () => {
    const cost = (depth: number): number => {
      const { window, control, made } = nested(depth);
      const before = window.work();
      expect([...control.labels]).toEqual(made);
      return window.work() - before;
    };
    const [small, large] = [cost(100), cost(400)];
    expect(large <= small * 4 + 100).toBe(true);
    expect(large < 400 * 12).toBe(true);
  });

  it("keeps the first labelable descendant rule", () => {
    const window = env();
    const [first, second] = [make(window, "input"), make(window, "input")];
    const outer = make(window, "label", {}, make(window, "span", {}, first), make(window, "label", {}, second));
    connect(window, outer);
    expect(first.labels.length).toBe(1);
    expect(second.labels.length).toBe(1);
    expect(second.labels[0] === outer).toBe(false);
    const button = make(window, "button", {}, make(window, "input"));
    const label = connect(window, make(window, "label", {}, button));
    expect(button.firstChild.labels.length).toBe(0);
    expect([...button.labels]).toEqual([label]);
  });
});

describe("INFO: a throwing meter cannot leave a change half done", () => {
  it("delivers a moved option, and one checked radio, then throws", () => {
    const window = counted();
    const from = connect(window, make(window, "select"));
    const to = connect(window, make(window, "select"));
    for (const value of ["a", "b"]) from.appendChild(make(window, "option", { value }));
    const moved = from.firstChild;
    window.fail(true);
    expect(() => to.appendChild(moved)).toThrow("meter");
    window.fail(false);
    expect([moved.parentNode === to, to.value, from.value]).toEqual([true, "a", "b"]);

    const first = connect(window, radio(window, "g", { checked: "" }));
    const second = radio(window, "g", { checked: "" });
    const body = window.document.body!; // reading `body` is itself metered
    window.fail(true);
    expect(() => body.appendChild(second)).toThrow("meter");
    expect([second.isConnected, first.checked, second.checked]).toEqual([true, false, true]);
    expect(() => body.removeChild(second)).toThrow("meter");
    expect(second.parentNode).toBe(null);
    window.fail(false);
    first.checked = true;
    connect(window, second);
    expect([first.checked, second.checked]).toEqual([false, true]);
  });

  it("changes nothing where the walk can come first", () => {
    const window = counted();
    const first = connect(window, radio(window, "g", { checked: "" }));
    const second = connect(window, radio(window, "g"));
    window.fail(true);
    expect(() => (second.checked = true)).toThrow("meter");
    expect([first.checked, second.checked]).toEqual([true, false]);
  });
});

describe("INFO: a cancelled radio click leaves one of the group checked", () => {
  function click(during: (radios: any[]) => void, checked = 0): boolean[] {
    const window = env();
    const radios = [radio(window, "g"), radio(window, "g"), radio(window, "g")];
    for (const each of radios) connect(window, each);
    if (checked >= 0) radios[checked].checked = true;
    radios[1].addEventListener("click", (event: any) => {
      during(radios);
      event.preventDefault();
    });
    radios[1].click();
    return radios.map((each) => each.checked);
  }

  it("settles again after restoring", () => {
    const third = (radios: any[]): void => void (radios[2].checked = true);
    expect(click(third)).toEqual([true, false, false]);
    expect(click(third, 1)).toEqual([false, true, false]);
    expect(click(third, -1)).toEqual([false, false, true]);
  });

  it("does not re-check a radio a listener moved out of the group", () => {
    expect(
      click((radios) => {
        radios[0].name = "elsewhere";
        radios[2].checked = true;
      }),
    ).toEqual([false, false, true]);
  });
});

describe("INFO: a new type is refused before it is set", () => {
  const refused = (budget: Partial<DomEnvBudget>, prepare: (input: any) => void, type: string): any => {
    const window = env(budget);
    const input = connect(window, make(window, "input"));
    prepare(input);
    const before = [input.type, input.value, input.getAttribute("type"), input.getAttribute("value")];
    expect(() => (input.type = type)).toThrow(DomBudgetError);
    expect([input.type, input.value, input.getAttribute("type"), input.getAttribute("value")]).toEqual(before);
    return input;
  };

  it("when the value would not fit as an attribute", () => {
    refused({ maxTreeBytes: 100 }, (input) => (input.value = "a".repeat(88)), "hidden");
  });

  it("when the cleaned value would be longer than the tree has room for", () => {
    refused({ maxTreeBytes: 15 }, (input) => (input.value = "a"), "color");
  });

  it("when one more attribute is one too many", () => {
    refused(
      { maxAttributesPerElement: 2 },
      (input) => {
        input.setAttribute("id", "i");
        input.value = "v";
      },
      "hidden",
    );
    refused(
      { maxAttributesPerElement: 2 },
      (input) => {
        input.setAttribute("id", "i");
        input.setAttribute("type", "text");
        input.value = "v";
      },
      "hidden",
    );
  });

  it("and follows where there is room", () => {
    const window = env({ maxAttributesPerElement: 2 });
    const input = make(window, "input", { type: "text", value: "old" });
    input.value = "new";
    input.type = "hidden";
    expect(input.value).toBe("new");
    input.removeAttribute("type");
    input.value = "x";
    input.removeAttribute("value");
    input.type = "file";
    expect(input.value).toBe("");
  });
});

describe("INFO: FormData is bounded (CWE-400, CWE-770)", () => {
  it("limits its entries and their bytes, each list on its own", () => {
    const window = env({ maxFormDataEntries: 3, maxTextOutputBytes: 10 });
    const form = connect(window, make(window, "form", {}, make(window, "input", { name: "n", value: "1" })));
    const data = new window.FormData(form);
    data.append("a", "2");
    data.append("b", "3");
    expect(() => data.append("c", "4")).toThrow("maxFormDataEntries");
    expect(() => data.set("c", "4")).toThrow("maxFormDataEntries");
    expect(() => data.set("a", "123456")).toThrow("maxTextOutputBytes");
    expect([...data.values()]).toEqual(["1", "2", "3"]);
    data.set("a", "12345"); // 10 bytes exactly
    data.delete("a");
    data.append("é", "123");
    expect(() => data.set("é", "1234567")).toThrow("maxTextOutputBytes");
    expect(new window.FormData(form).get("n")).toBe("1");
  });

  it("refuses a form that gives too much", () => {
    const window = env({ maxFormDataEntries: 2 });
    const form = connect(window, make(window, "form"));
    for (const name of ["a", "b", "c"]) form.appendChild(make(window, "input", { name }));
    expect(() => new window.FormData(form)).toThrow("maxFormDataEntries");
    const small = env({ maxTextOutputBytes: 8 });
    const wide = connect(small, make(small, "form"));
    for (const name of ["a", "b"]) wide.appendChild(make(small, "input", { name, value: "1234" }));
    expect(() => new small.FormData(wide)).toThrow("maxTextOutputBytes");
  });

  it("has the default budget when made by hand", () => {
    const data = new (env().FormData)();
    for (let i = 0; i < 100_000; i++) data.append("", "");
    expect(() => data.append("", "")).toThrow("maxFormDataEntries");
  });
});

describe("classList coerces its arguments before reading the tokens (CWE-367)", () => {
  const extra = "x".repeat(200);
  type Call = (list: any, argument: () => any) => unknown;

  // Each call's `toString` adds `extra` to the same list while it is coerced.
  const calls: [string, Call, string, unknown][] = [
    ["add", (list, argument) => list.add(argument()), "c", undefined],
    ["remove", (list, argument) => list.remove(argument()), "a", undefined],
    ["toggle", (list, argument) => list.toggle(argument()), "c", true],
    ["replace, old", (list, argument) => list.replace(argument(), "z"), "a", true],
    ["replace, new", (list, argument) => list.replace("a", argument()), "z", true],
    ["contains", (list, argument) => list.contains(argument()), extra, true],
  ];

  it("loses no class, and counts the bytes of what is stored", () => {
    for (const [method, call, text, returned] of calls) {
      const run = (hostile: boolean): [unknown, string, number] => {
        const window = env({ maxTreeBytes: MAX });
        const node = connect(window, make(window, "div", { class: "a b" }));
        const add = (): void => node.classList.add(extra);
        if (!hostile) add();
        const result = call(node.classList, () => (hostile ? sneaky(add, text) : text));
        return [result, node.className, free(window, MAX)];
      };
      const [result, classes, bytes] = run(true);
      expect([method, result, classes, bytes]).toEqual([method, ...run(false)]);
      expect([method, result, classes.split(" ").includes(extra)]).toEqual([method, returned, true]);
    }
  });

  it("refuses a borrowed method before coercing anything", () => {
    const list = make(env(), "div").classList;
    let asked = 0;
    const argument = sneaky(() => asked++, "a");
    for (const method of ["contains", "add", "remove", "toggle", "replace"]) {
      expect(() => list[method].call({}, argument, argument)).toThrow("not a token list");
    }
    expect(asked).toBe(0);
  });
});

describe("LOW-1: a meter that throws during a radio click", () => {
  type Meter = { step(amount: number): void };

  /** A radio click in which the meter throws `errors[i]` at step `at + i`. */
  function click(at: number, sticky: boolean, cancel: boolean): { thrown: unknown; errors: Error[]; checked: boolean[] } {
    let step = 0;
    let armed = false;
    const errors: Error[] = [];
    const meter: Meter = {
      step() {
        if (!armed) return;
        const n = step++;
        if (n === at || (sticky && n > at)) {
          errors.push(new Error(`meter ${n}`));
          throw errors[errors.length - 1];
        }
      },
    };
    const window = createDomEnvironment({ window: {}, meter });
    const first = connect(window, radio(window, "g", { checked: "" }));
    const second = connect(window, radio(window, "g"));
    const floating = connect(window, radio(window, "g", { form: "nowhere" }));
    if (cancel) second.addEventListener("click", (event: any) => event.preventDefault());
    let thrown: unknown = null;
    armed = true;
    try {
      second.click();
    } catch (error) {
      thrown = error;
    }
    armed = false;
    return { thrown, errors, checked: [first.checked, second.checked, floating.checked] };
  }

  it("throws the meter's own error, whichever step it is, and leaves one checked", () => {
    let carried = 0;
    for (const cancel of [false, true]) {
      for (const sticky of [false, true]) {
        let at = 0;
        for (; at < 200; at++) {
          const { thrown, errors, checked } = click(at, sticky, cancel);
          if (errors.length === 0) break;
          expect(thrown).toBe(errors[0]);
          expect(checked.filter(Boolean).length).toBe(1);
          // Of later errors at most one travels with it, as its cause.
          const { cause } = errors[0] as Error & { cause?: unknown };
          if (cause !== undefined) {
            expect(errors.includes(cause as Error)).toBe(true);
            carried++;
          }
        }
        expect(at > 2 && at < 200).toBe(true);
      }
    }
    expect(carried > 0).toBe(true);
  });
});

describe("INFO-1: a form that changes its id, arrives or leaves", () => {
  function setup(): { window: Made; named: any; loose: any; form: any } {
    const window = env();
    const named = connect(window, radio(window, "g", { form: "f" }));
    const form = make(window, "form", { id: "f" });
    const loose = connect(window, radio(window, "g"));
    return { window, named, loose, form };
  }
  /** Check the radio with `form="f"` and the owner-less one, then `change`. */
  function after(start: (s: ReturnType<typeof setup>) => void, change: (s: ReturnType<typeof setup>) => void): boolean[] {
    const s = setup();
    start(s);
    s.named.checked = true;
    s.loose.checked = true;
    change(s);
    return [s.named.checked, s.loose.checked];
  }
  const present = (s: ReturnType<typeof setup>): void => void connect(s.window, s.form);

  it("settles the radios that name it when they join a group", () => {
    const body = (s: ReturnType<typeof setup>): any => s.window.document.body!;
    expect(after(present, () => {})).toEqual([true, true]);
    expect(after(present, (s) => body(s).removeChild(s.form))).toEqual([true, false]);
    expect(after(present, (s) => s.form.setAttribute("id", "other"))).toEqual([true, false]);
    expect(after(present, (s) => s.form.removeAttribute("id"))).toEqual([true, false]);
    expect(after(present, (s) => make(s.window, "div").appendChild(s.form))).toEqual([true, false]);
    // A move within the tree takes the form away only for an instant.
    expect(after(present, (s) => body(s).insertBefore(s.form, body(s).firstChild))).toEqual([true, true]);
    expect(after(present, (s) => (body(s).textContent = ""))).toEqual([true, true]);
  });

  it("leaves other forms and unnamed ones alone", () => {
    const other = (s: ReturnType<typeof setup>): void => {
      present(s);
      connect(s.window, make(s.window, "form"));
      connect(s.window, make(s.window, "div", {}, make(s.window, "form", { id: "z" })));
    };
    expect(after(other, () => {})).toEqual([true, true]);
    // A form arriving takes the radio that names it out of the loose group.
    expect(after(() => {}, present)).toEqual([false, true]);
    const div = after(present, (s) => s.window.document.body!.appendChild(make(s.window, "div", { id: "x" })).setAttribute("id", "y"));
    expect(div).toEqual([true, true]);
  });
});

describe("INFO-2: the tree is surveyed only when a form has to be looked up", () => {
  it("does not survey a detached tree for its floating radios", () => {
    const window = counted();
    const root = make(window, "div");
    for (let i = 0; i < 500; i++) root.appendChild(make(window, "i"));
    const floating = root.appendChild(radio(window, "g", { form: "f", checked: "" }));
    const plain = root.appendChild(radio(window, "g"));
    const before = window.work();
    plain.checked = true;
    expect(window.work() - before < 50).toBe(true);
    expect(floating.checked).toBe(false);
  });
});

/** An environment whose meter adds up the work reported to it. */
function metered(budget: Partial<DomEnvBudget> = {}): Made & { work(): number } {
  let work = 0;
  const meter = { step: (amount: number): void => void (work += amount) };
  return { ...createDomEnvironment({ window: {}, meter, budget }), work: () => work };
}

/** Run `task` as a listener, and give back what it threw. */
function inTask(window: Made, task: () => void): unknown {
  const button = connect(window, make(window, "div"));
  let thrown: unknown = null;
  button.addEventListener("click", () => {
    try {
      task();
    } catch (error) {
      thrown = error;
    }
  });
  button.click();
  return thrown;
}

describe("slice 5 review LOW-1: moving forms is stopped by maxWorkPerTask (CWE-400, CWE-407)", () => {
  /** 500 nodes, a form, and a radio that names `wanted`. */
  function page(wanted: string | null): { window: Made; form: any; box: any } {
    const window = env({ maxWorkPerTask: 5000 });
    for (let i = 0; i < 500; i++) connect(window, make(window, "i"));
    const box = connect(window, make(window, "div"));
    const form = box.appendChild(make(window, "form", { id: "x" }));
    const attributes: Record<string, string> = { type: "radio", name: "r", checked: "" };
    if (wanted !== null) attributes.form = wanted;
    // A second group of the same name, so that the owner has to be looked up.
    connect(window, make(window, "form", { id: "y" }));
    connect(window, make(window, "input", { type: "radio", name: "r", form: "y", checked: "" }));
    connect(window, make(window, "input", attributes));
    return { window, form, box };
  }

  const ways: [string, (box: any, form: any) => void][] = [
    ["removeChild then appendChild", (box, form) => box.appendChild(box.removeChild(form))],
    ["textContent then appendChild", (box, form) => ((box.textContent = ""), box.appendChild(form))],
    ["a move", (box, form) => box.parentNode.appendChild(form) && box.appendChild(form)],
  ];

  it("refuses the loop before a change, leaving the form where it was", () => {
    for (const [way, move] of ways) {
      const { window, form, box } = page("x");
      let done = 0;
      const thrown = inTask(window, () => {
        for (; done < 1500; done++) move(box, form);
      });
      expect([way, (thrown as DomBudgetError).limit]).toEqual([way, "maxWorkPerTask"]);
      expect([way, done < 20]).toEqual([way, true]);
      expect([way, form.isConnected]).toEqual([way, true]);
    }
  });

  it("does not refuse it when no radio names a form (negative control)", () => {
    for (const [way, move] of ways) {
      const { window, form, box } = page(null);
      let done = 0;
      const thrown = inTask(window, () => {
        for (; done < 200; done++) move(box, form);
      });
      expect([way, thrown, done]).toEqual([way, null, 200]);
    }
  });

  it("lets a spent task still move a form nothing names (negative control)", () => {
    for (const [wanted, limit] of [
      ["x", "maxWorkPerTask"],
      [null, undefined],
    ] as const) {
      for (const [way, move] of ways) {
        const window = env({ maxWorkPerTask: 100 });
        const box = connect(window, make(window, "div"));
        const form = box.appendChild(make(window, "form", { id: "x" }));
        if (wanted !== null) {
          connect(window, make(window, "input", { type: "radio", name: "r", form: wanted, checked: "" }));
        }
        for (let i = 0; i < 200; i++) connect(window, make(window, "i"));
        const thrown = inTask(window, () => {
          expect(() => window.document.querySelector("video")).toThrow("maxWorkPerTask");
          move(box, form);
        });
        expect([way, (thrown as DomBudgetError | null)?.limit]).toEqual([way, limit]);
      }
    }
  });

  it("refuses a form joining or leaving the document from a spent task", () => {
    const window = env({ maxWorkPerTask: 100 });
    connect(window, make(window, "input", { type: "radio", name: "r", form: "x", checked: "" }));
    for (let i = 0; i < 200; i++) connect(window, make(window, "i"));
    // Deep in its own tree, so that joining is no deeper and measures nothing.
    const loose = make(window, "form", { id: "x" });
    let home = make(window, "div", {}, loose);
    for (let i = 0; i < 6; i++) home = make(window, "div", {}, home);
    const parent = loose.parentNode;
    const placed = connect(window, make(window, "form", { id: "x" }));
    const elsewhere = make(window, "div");
    const body = window.document.body!; // the getter itself is metered
    const thrown = inTask(window, () => {
      expect(() => window.document.querySelector("video")).toThrow("maxWorkPerTask");
      expect(() => body.appendChild(loose)).toThrow("maxWorkPerTask");
      expect(() => elsewhere.appendChild(placed)).toThrow("maxWorkPerTask");
    });
    expect([thrown, loose.parentNode === parent, placed.parentNode === body]).toEqual([null, true, true]);
  });

  /** The work of clearing a box of `count` forms that a radio names. */
  function clearing(count: number): number {
    const window = metered();
    const box = connect(window, make(window, "div"));
    for (let i = 0; i < count; i++) box.appendChild(make(window, "form", { id: "x" }));
    // Another group of the name, so that each settling surveys the tree.
    connect(window, make(window, "form", { id: "y" }));
    connect(window, make(window, "input", { type: "radio", name: "r", form: "y", checked: "" }));
    const radio = connect(window, make(window, "input", { type: "radio", name: "r", form: "x", checked: "" }));
    const before = window.work();
    box.textContent = "";
    expect([box.firstChild, radio.checked, radio.form]).toEqual([null, true, null]);
    return window.work() - before;
  }

  it("settles once when textContent removes many forms", () => {
    const small = clearing(100);
    expect(small > 0).toBe(true);
    expect(clearing(400) < small * 6).toBe(true);
  });

  it("still settles what the cleared forms held apart (negative control)", () => {
    const window = env();
    const box = connect(window, make(window, "div"));
    box.appendChild(make(window, "form", { id: "a" }));
    box.appendChild(make(window, "form", { id: "b" }));
    const radios = ["a", "b"].map((form) =>
      connect(window, make(window, "input", { type: "radio", name: "r", form, checked: "" })),
    );
    expect(radios.map((radio) => radio.checked)).toEqual([true, true]);
    box.textContent = ""; // both now have no form, so they are one group
    expect(radios.map((radio) => radio.checked)).toEqual([false, true]);
  });
});

describe("slice 5 review INFO-1: any element can take a form's id", () => {
  function page(): { window: Made; early: any; radios: any[] } {
    const window = env();
    const early = connect(window, make(window, "div"));
    connect(window, make(window, "form", { id: "a" }));
    const radios = ["a", "b"].map((form) =>
      connect(window, make(window, "input", { type: "radio", name: "r", form, checked: "" })),
    );
    return { window, early, radios };
  }

  it("re-checks the group when an earlier element takes the id", () => {
    const { early, radios } = page();
    expect(radios.map((radio) => radio.checked)).toEqual([true, true]);
    early.id = "a"; // the first radio now has no form, as the second has none
    expect(radios.map((radio) => radio.checked)).toEqual([true, false]);
  });

  it("and when it gives the id up", () => {
    const { window, early, radios } = page();
    early.id = "b";
    const late = connect(window, make(window, "form", { id: "b" })); // hidden behind `early`
    const inner = late.appendChild(make(window, "input", { type: "radio", name: "r", checked: "" }));
    expect([radios[1].form, radios[1].checked, inner.checked]).toEqual([null, true, true]);
    early.removeAttribute("id");
    expect([radios[1].form, radios[1].checked, inner.checked]).toEqual([late, true, false]);
  });

  it("refuses the id change once the task is spent, only if a radio names a form", () => {
    for (const [wanted, limit] of [
      ["a", "maxWorkPerTask"],
      [null, undefined],
    ] as const) {
      const window = env({ maxWorkPerTask: 100 });
      const other = connect(window, make(window, "div"));
      if (wanted !== null) connect(window, make(window, "input", { type: "radio", name: "r", form: wanted, checked: "" }));
      for (let i = 0; i < 200; i++) connect(window, make(window, "i"));
      const thrown = inTask(window, () => {
        try {
          window.document.getElementById("none"); // unmetered
          window.document.querySelector("video"); // spends the task
        } catch {
          // spent
        }
        other.id = "z";
      });
      expect((thrown as DomBudgetError | null)?.limit).toBe(limit);
    }
  });
});
