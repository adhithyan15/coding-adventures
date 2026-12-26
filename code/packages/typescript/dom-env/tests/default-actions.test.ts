/** Default actions (BR05 §5.4), focus, and `resetDocument` (§7.4). */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DomNotImplementedError, resetDocument } from "../src/index.js";
import type { DomEnvironment, Event, HTMLElement, HTMLFormElement, HTMLInputElement } from "../src/index.js";
import { env, nest, reporting } from "./support.js";

function make(made: DomEnvironment, parent: HTMLElement, tag: string, attributes: Record<string, string> = {}): HTMLElement {
  const element = parent.appendChild(made.document.createElement(tag));
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  return element;
}

const input = (made: DomEnvironment, parent: HTMLElement, type: string, attributes: Record<string, string> = {}) =>
  make(made, parent, "input", { type, ...attributes }) as HTMLInputElement;

const click = (made: DomEnvironment, target: HTMLElement): boolean =>
  target.dispatchEvent(new made.MouseEvent("click", { bubbles: true, cancelable: true }));

/** Record `type` events that reach the body, with what `say` reports. */
function record(made: DomEnvironment, types: string[], say: (event: Event) => string = (event) => event.type): string[] {
  const seen: string[] = [];
  for (const type of types) made.document.body!.addEventListener(type, (event: Event) => seen.push(say(event)));
  return seen;
}

describe("checkbox and radio", () => {
  it("toggles before the click listeners, then fires input and change", () => {
    const made = reporting();
    const box = input(made, made.document.body!, "CheckBox");
    const seen = record(made, ["click", "input", "change"], (event) => `${event.type}:${box.checked}`);
    click(made, box);
    click(made, box);
    expect(seen.join(" ")).toBe("click:true input:true change:true click:false input:false change:false");
  });

  it("reverts when cancelled, restoring the link to the attribute", () => {
    const made = reporting();
    const box = input(made, made.document.body!, "checkbox");
    const seen = record(made, ["click", "input", "change"]);
    box.addEventListener("click", (event: Event) => {
      expect(box.checked).toBe(true);
      event.preventDefault();
    });
    expect(click(made, box)).toBe(false);
    expect([box.checked, seen.join(" ")]).toEqual([false, "click"]);
    box.defaultChecked = true; // still following the attribute
    expect([box.checked, box.defaultChecked]).toEqual([true, true]);
    box.defaultChecked = false;
    expect(box.checked).toBe(false);
  });

  it("toggles outside the document without input or change, and only on a mouse click", () => {
    const made = reporting();
    const box = made.document.createElement("input") as HTMLInputElement;
    box.setAttribute("type", "checkbox");
    let changes = 0;
    box.addEventListener("change", () => changes++);
    click(made, box);
    expect([box.checked, changes]).toEqual([true, 0]);
    box.dispatchEvent(new made.Event("click"));
    box.dispatchEvent(new made.MouseEvent("mousedown"));
    expect(box.checked).toBe(true);
  });

  it("keeps one radio of a name, form and tree checked, and reverts the group", () => {
    const made = reporting();
    const body = made.document.body!;
    const form = make(made, body, "form");
    const a = input(made, body, "radio", { name: "n", checked: "" });
    const b = input(made, body, "radio", { name: "n" });
    const other = input(made, body, "radio", { name: "m", checked: "" });
    const inForm = input(made, form, "radio", { name: "n", checked: "" });
    const loose = input(made, body, "radio", { checked: "" });
    const box = input(made, body, "checkbox", { name: "n", checked: "" });
    const state = (): boolean[] => [a, b, other, inForm, loose, box].map((each) => each.checked);
    const seen = record(made, ["change"]);
    click(made, b);
    expect(state()).toEqual([false, true, true, true, true, true]);
    click(made, b); // a checked radio stays checked
    expect(seen.length).toBe(2);
    a.addEventListener("click", (event: Event) => event.preventDefault());
    click(made, a);
    expect(state()).toEqual([false, true, true, true, true, true]);
    a.checked = true;
    expect(state()).toEqual([true, false, true, true, true, true]);
    a.checked = false;
    loose.checked = true;
    expect(state()).toEqual([false, false, true, true, true, true]);
  });
});

describe("labels", () => {
  it("click their control, by containment or by `for`", () => {
    const made = reporting();
    const body = made.document.body!;
    const around = make(made, body, "label");
    const text = make(made, around, "span");
    make(made, around, "input", { type: "hidden" });
    const inner = input(made, around, "checkbox");
    const named = make(made, body, "label", { for: "far" });
    const far = input(made, body, "checkbox", { id: "far" });
    click(made, text);
    click(made, named);
    expect([inner.checked, far.checked]).toEqual([true, true]);
    // A click on the control itself is not sent back to it.
    click(made, inner);
    expect(inner.checked).toBe(false);
  });

  it("do not send a click back to a control it came from", () => {
    const made = reporting();
    const button = make(made, made.document.body!, "button", { type: "button", id: "outer" });
    const label = make(made, button, "label", { for: "outer" });
    let clicks = 0;
    button.addEventListener("click", () => clicks++);
    click(made, make(made, label, "span"));
    expect(clicks).toBe(1);
  });

  it("search past text and SVG nodes for their control", () => {
    const made = reporting();
    const label = make(made, made.document.body!, "label");
    label.appendChild(made.document.createTextNode("name "));
    label.appendChild(made.document.createElementNS("http://www.w3.org/2000/svg", "input"));
    const box = input(made, label, "checkbox");
    click(made, label);
    expect(box.checked).toBe(true);
  });

  it("do nothing without a usable control", () => {
    const made = reporting();
    const body = made.document.body!;
    const seen = record(made, ["click"], (event) => (event.target as HTMLElement).tagName);
    make(made, body, "div", { id: "plain" });
    input(made, body, "checkbox", { id: "off", disabled: "" });
    make(made, body, "input", { type: "hidden", id: "hidden" });
    for (const target of ["plain", "off", "hidden", "nowhere", ""]) click(made, make(made, body, "label", { for: target }));
    click(made, make(made, body, "label"));
    expect(seen).toEqual(["LABEL", "LABEL", "LABEL", "LABEL", "LABEL", "LABEL"]);
  });

  it("are reached only by a bubbling click, and a plain element has no action", () => {
    const made = reporting();
    const label = make(made, made.document.body!, "label");
    const box = input(made, label, "checkbox");
    const text = make(made, label, "span");
    text.dispatchEvent(new made.MouseEvent("click"));
    expect(box.checked).toBe(false);
    expect(click(made, make(made, made.document.body!, "div"))).toBe(true);
    // A target that is not an HTML element is passed over.
    const svg = label.appendChild(made.document.createElementNS("http://www.w3.org/2000/svg", "svg") as never) as HTMLElement;
    click(made, svg);
    expect(box.checked).toBe(true);
  });

  it("yield to an anchor or a button inside them, but an anchor with no href does not count", () => {
    const made = reporting();
    const label = make(made, made.document.body!, "label");
    const box = input(made, label, "checkbox");
    for (const [tag, attributes, checks] of [
      ["a", { href: "/x" }, false],
      ["button", { type: "button" }, false],
      ["select", {}, false],
      ["textarea", {}, false],
      ["a", {}, true],
    ] as const) {
      box.checked = false;
      click(made, make(made, label, tag, attributes));
      expect([tag, box.checked]).toEqual([tag, checks]);
    }
  });
});

describe("submit and reset", () => {
  it("fires submit at the form with its submitter", () => {
    const made = reporting();
    const form = make(made, made.document.body!, "form", { action: "https://example.invalid/" });
    const seen: unknown[] = [];
    form.addEventListener("submit", (event: any) => {
      seen.push(event.submitter, event.bubbles, event.cancelable, event.target);
    });
    const buttons = [
      make(made, form, "button"),
      make(made, form, "button", { type: "SUBMIT" }),
      make(made, form, "button", { type: "nonsense" }),
      input(made, form, "submit"),
      input(made, form, "image"),
    ];
    for (const button of buttons) {
      seen.length = 0;
      click(made, button);
      expect(seen.length).toBe(4);
      expect(seen[0]).toBe(button);
      expect([seen[1], seen[2]]).toEqual([true, true]);
      expect(seen[3]).toBe(form);
    }
    seen.length = 0;
    const span = make(made, buttons[0], "span");
    click(made, span);
    expect(seen[0]).toBe(buttons[0]);
    seen.length = 0;
    for (const inert of [make(made, form, "button", { type: "button" }), input(made, form, "text"), input(made, form, "button")]) {
      click(made, inert);
    }
    const prevented = make(made, form, "button");
    prevented.addEventListener("click", (event: Event) => event.preventDefault());
    click(made, prevented);
    expect(seen).toEqual([]);
  });

  it("reads the button after its listeners have run", () => {
    const made = reporting();
    const form = make(made, made.document.body!, "form");
    let submits = 0;
    form.addEventListener("submit", () => submits++);
    for (const change of [
      (button: HTMLElement) => button.setAttribute("type", "button"),
      (button: HTMLElement) => button.setAttribute("disabled", ""),
      (button: HTMLElement) => made.document.body!.appendChild(button),
    ]) {
      const button = make(made, form, "button");
      button.addEventListener("click", () => change(button));
      click(made, button);
    }
    expect(submits).toBe(0);
    const late = make(made, form, "button", { type: "button" });
    late.addEventListener("click", () => late.setAttribute("type", "submit"));
    click(made, late);
    expect(submits).toBe(1);
  });

  it("does not submit a detached form, a button outside one, or from a key", () => {
    const made = reporting();
    let submits = 0;
    const form = made.document.createElement("form");
    form.addEventListener("submit", () => submits++);
    click(made, make(made, form, "button"));
    click(made, make(made, made.document.body!, "button"));
    made.document.body!.appendChild(form);
    make(made, form, "button").dispatchEvent(new made.KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(submits).toBe(0);
  });

  it("does not re-enter while submit or reset is being delivered", () => {
    const made = reporting();
    const form = make(made, made.document.body!, "form") as HTMLFormElement;
    const submit = make(made, form, "button");
    let submits = 0;
    let resets = 0;
    form.addEventListener("submit", () => {
      submits++;
      click(made, submit);
    });
    form.addEventListener("reset", () => {
      resets++;
      form.reset();
    });
    click(made, submit);
    form.reset();
    click(made, submit);
    expect([submits, resets, made.errors.length]).toEqual([2, 1, 0]);
  });

  it("restores checkedness on reset, by button or method, unless cancelled", () => {
    const made = reporting();
    const form = make(made, made.document.body!, "form") as HTMLFormElement;
    const box = input(made, make(made, form, "div"), "checkbox");
    const reset = make(made, form, "button", { type: "reset" });
    for (const restore of [() => click(made, reset), () => form.reset(), () => click(made, input(made, form, "reset"))]) {
      box.checked = true;
      restore();
      expect(box.checked).toBe(false);
    }
    box.checked = true;
    form.addEventListener("reset", (event: Event) => event.preventDefault());
    form.reset();
    expect(box.checked).toBe(true);
    // A form that is not in the document resets too.
    const loose = made.document.createElement("form") as HTMLFormElement;
    const other = input(made, loose, "checkbox");
    other.checked = true;
    loose.reset();
    expect(other.checked).toBe(false);
  });

  it("says so when the `form` attribute, a slice 4 member, would matter", () => {
    const made = env();
    const button = make(made, made.document.body!, "button", { form: "elsewhere" });
    expect(() => click(made, button)).toThrow(DomNotImplementedError);
    // A radio needs its form before the listeners run; nothing is left behind.
    const radio = input(made, made.document.body!, "radio", { name: "n", form: "elsewhere" });
    const event = new made.MouseEvent("click");
    for (let i = 0; i < 100; i++) expect(() => radio.dispatchEvent(event)).toThrow(DomNotImplementedError);
    expect([radio.checked, event.eventPhase, event.composedPath()]).toEqual([false, 0, []]);
  });
});

describe("disabled controls", () => {
  it("have no activation, directly or through a fieldset", () => {
    const made = reporting();
    const form = make(made, made.document.body!, "form");
    let submits = 0;
    let heard = 0;
    form.addEventListener("submit", () => submits++);
    const off = make(made, form, "button", { disabled: "" });
    off.addEventListener("click", () => heard++);
    click(made, off);
    const set = make(made, form, "fieldset", { disabled: "" });
    make(made, set, "div");
    const legend = make(made, set, "legend");
    const inLegend = input(made, legend, "checkbox");
    const inSet = input(made, make(made, set, "div"), "checkbox");
    click(made, make(made, set, "button"));
    click(made, inSet);
    click(made, inLegend);
    // The listeners still run; only the default action is withheld.
    expect([submits, heard, inSet.checked, inLegend.checked]).toEqual([0, 1, false, true]);
    const open = make(made, form, "fieldset");
    const free = input(made, open, "checkbox");
    click(made, free);
    expect(free.checked).toBe(true);
  });
});

describe("focus", () => {
  it("fires blur, focusout, focus, focusin with relatedTarget", () => {
    const made = reporting();
    const body = made.document.body!;
    const a = input(made, body, "text", { id: "a" });
    const b = input(made, body, "text", { id: "b" });
    const seen: string[] = [];
    for (const type of ["blur", "focusout", "focus", "focusin"]) {
      made.document.addEventListener(
        type,
        (event: any) => {
          const active = made.document.activeElement as HTMLElement;
          seen.push(`${type}:${event.target.id}:${event.relatedTarget?.id ?? "-"}:${active.id || active.tagName}`);
          expect([event.bubbles, event.view]).toEqual([type.length > 5, made.window]);
        },
        true,
      );
    }
    expect(made.document.activeElement).toBe(body);
    a.focus();
    a.focus();
    b.focus();
    a.blur();
    b.blur();
    expect(seen).toEqual([
      "focus:a:-:a",
      "focusin:a:-:a",
      "blur:a:b:BODY",
      "focusout:a:b:BODY",
      "focus:b:a:b",
      "focusin:b:a:b",
      "blur:b:-:BODY",
      "focusout:b:-:BODY",
    ]);
  });

  it("goes only to focusable, connected, enabled elements", () => {
    const made = env();
    const body = made.document.body!;
    const can = (element: HTMLElement): boolean => {
      element.focus();
      const took = made.document.activeElement === element;
      element.blur();
      return took;
    };
    const yes = [
      make(made, body, "button"),
      make(made, body, "select"),
      make(made, body, "textarea"),
      make(made, body, "iframe"),
      make(made, body, "input"),
      make(made, body, "a", { href: "" }),
      make(made, body, "div", { tabindex: "-1" }),
      make(made, body, "div", { contenteditable: "" }),
      body.appendChild(made.document.createElementNS("http://www.w3.org/2000/svg", "g") as never) as HTMLElement,
    ];
    yes[8].tabIndex = 0;
    for (const element of yes) expect([element.tagName, can(element)]).toEqual([element.tagName, true]);
    const no = [
      make(made, body, "div"),
      make(made, body, "a"),
      make(made, body, "div", { tabindex: "x" }),
      make(made, body, "div", { contenteditable: "false" }),
      make(made, body, "input", { type: "hidden" }),
      make(made, body, "button", { disabled: "", tabindex: "0" }),
      made.document.createElement("button"),
    ];
    for (const element of no) expect([element.tagName, can(element)]).toEqual([element.tagName, false]);
  });

  it("reads tabIndex by the HTML integer rules", () => {
    const made = env();
    const div = made.document.createElement("div");
    expect([div.tabIndex, made.document.createElement("button").tabIndex]).toEqual([-1, 0]);
    for (const [text, value] of [
      ["3", 3],
      [" \t+7px", 7],
      ["-2", -2],
      ["-0", 0],
      ["2147483647", 2147483647],
      ["2147483648", -1],
      ["-2147483649", -1],
      ["9".repeat(10_000), -1],
      ["", -1],
      ["-", -1],
      [".5", -1],
    ] as const) {
      div.setAttribute("tabindex", text);
      expect([text.slice(0, 20), div.tabIndex]).toEqual([text.slice(0, 20), value]);
    }
    div.tabIndex = 4.9;
    expect(div.getAttribute("tabindex")).toBe("4");
  });

  it("is lost, silently, when the element or an ancestor leaves the tree or moves", () => {
    const made = reporting();
    const { div, p, button } = nest(made);
    let events = 0;
    button.onblur = () => events++;
    button.focus();
    made.document.body!.appendChild(made.document.createElement("i"));
    expect(made.document.activeElement).toBe(button);
    made.document.body!.appendChild(div);
    expect(made.document.activeElement).toBe(made.document.body);
    button.focus();
    div.removeChild(p);
    expect([made.document.activeElement === made.document.body, events]).toEqual([true, 0]);
  });

  it("stops when a listener overtakes the change", () => {
    for (const [on, act] of [
      ["blur", "focus"],
      ["focusout", "focus"],
      ["focus", "focus"],
      ["blur", "remove"],
    ] as const) {
      const made = reporting();
      const body = made.document.body!;
      const a = input(made, body, "text");
      const b = input(made, body, "text");
      const c = input(made, body, "text");
      a.focus();
      const late: string[] = [];
      b.addEventListener("focusin", () => late.push("focusin b"));
      const target = on === "focus" ? b : a;
      target.addEventListener(on, () => (act === "focus" ? c.focus() : body.removeChild(b)), { once: true });
      b.focus();
      expect(made.document.activeElement).toBe(act === "focus" ? c : body);
      expect(late).toEqual([]);
      expect(made.errors).toEqual([]);
    }
  });

  it("dispatched focus events move nothing", () => {
    const made = env();
    const { button } = nest(made);
    button.dispatchEvent(new made.FocusEvent("focus"));
    expect(made.document.activeElement).toBe(made.document.body);
  });
});

describe("resetDocument (BR05 §7.4)", () => {
  it("empties head and body and clears focus, keeping document and window listeners", () => {
    const made = reporting();
    const { document } = made;
    let heard = 0;
    document.addEventListener("go", () => heard++);
    made.addEventListener("go", () => heard++);
    document.body!.addEventListener("go", () => heard++);
    const { button } = nest(made);
    document.head!.appendChild(document.createElement("style"));
    button.focus();
    const body = document.body!;
    resetDocument(document);
    expect([body.childNodes.length, document.head!.childNodes.length]).toEqual([0, 0]);
    expect(document.body).toBe(body);
    expect(document.activeElement).toBe(body);
    body.dispatchEvent(new made.Event("go", { bubbles: true }));
    expect(heard).toBe(3);
  });

  it("copes with a missing head or body, and takes only a dom-env document", () => {
    const made = env();
    made.document.documentElement!.textContent = "";
    resetDocument(made.document);
    expect(made.document.activeElement).toBe(made.document.documentElement);
    made.document.textContent = "";
    for (const bad of [{}, null, env().document.body]) expect(() => resetDocument(bad as never)).toThrow(TypeError);
  });
});
