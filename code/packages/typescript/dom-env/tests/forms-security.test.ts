import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError, DomError } from "../src/index.js";
import { env, metered, reporting } from "./support.js";

type Made = ReturnType<typeof env>;

function make(window: Made, tag: string, attributes: Record<string, string> = {}): any {
  const element = window.document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  return element;
}

const connect = (window: Made, node: any): any => window.document.body!.appendChild(node);

describe("bounds (CWE-400, CWE-770)", () => {
  it("counts a set value toward the tree, and gives it back", () => {
    const window = env({ maxTreeBytes: 100 });
    const first = connect(window, make(window, "input"));
    const second = connect(window, make(window, "textarea"));
    first.value = "a".repeat(60);
    expect(() => (second.value = "b".repeat(60))).toThrow(DomBudgetError);
    expect(second.value).toBe("");
    first.value = "a".repeat(10);
    second.value = "b".repeat(60);
    const form = connect(window, make(window, "form"));
    form.appendChild(second);
    form.reset();
    first.value = "a".repeat(70);
    first.type = "hidden"; // the bytes move to the attribute, once
    expect(first.value.length).toBe(70);
  });

  it("keeps a set value when there is no room to make it an attribute", () => {
    const window = env({ maxTreeBytes: 100 });
    const input = connect(window, make(window, "input"));
    input.value = "a".repeat(88);
    expect(() => (input.type = "hidden")).toThrow(DomBudgetError);
    input.removeAttribute("type");
    expect(input.value).toBe("a".repeat(88));
  });

  it("lets a removed control take its bytes with it", () => {
    const window = env({ maxTreeBytes: 100 });
    const first = connect(window, make(window, "input"));
    first.value = "a".repeat(90);
    window.document.body!.removeChild(first);
    connect(window, make(window, "input")).value = "b".repeat(90);
    expect(() => connect(window, first)).toThrow(DomBudgetError);
  });

  it("bounds one value (negative control: one byte more)", () => {
    const window = env({ maxValueBytes: 8 });
    for (const tag of ["input", "textarea"]) {
      const control = make(window, tag);
      control.value = "12345678";
      expect(() => (control.value = "123456789")).toThrow(DomBudgetError);
      expect(control.value).toBe("12345678");
    }
  });

  it("bounds the options of a select, however they arrive", () => {
    const window = env({ maxOptionsPerSelect: 3 });
    const select = connect(window, make(window, "select"));
    const group = make(window, "optgroup");
    for (let i = 0; i < 3; i++) group.appendChild(make(window, "option"));
    select.appendChild(group);
    select.appendChild(group); // moving what is counted is not adding
    expect(() => select.appendChild(make(window, "option"))).toThrow("maxOptionsPerSelect");
    expect(() => group.appendChild(make(window, "option"))).toThrow(DomBudgetError);
    expect(select.options.length).toBe(3);
    select.appendChild(make(window, "span"));
    make(window, "div").appendChild(make(window, "option"));
  });

  it("charges the selection and radio walks to the task", () => {
    const window = env({ maxWorkPerTask: 300 });
    const refused: unknown[] = [];
    const select = connect(window, make(window, "select"));
    for (let i = 0; i < 50; i++) select.appendChild(make(window, "option", { value: `${i}` }));
    const button = connect(window, make(window, "div"));
    const radio = make(window, "input", { type: "radio", name: "r", checked: "" });
    button.addEventListener("click", () => {
      try {
        for (;;) select.value = "49";
      } catch (error) {
        refused.push(error);
      }
      // The task's work is spent: a change that would need a walk is refused
      // before anything moves.
      for (const change of [
        () => connect(window, radio),
        () => radio.setAttribute("name", "s"),
        () => (select.firstChild.selected = true),
        () => select.removeChild(select.lastChild),
        () => select.setAttribute("multiple", ""),
        () => new window.FormData(make(window, "form")),
        () => (radio.checked = false),
        () => select.form,
        () => select.labels,
        () => (select.textContent = ""),
      ]) {
        try {
          change();
        } catch (error) {
          refused.push(error);
        }
      }
    });
    button.click();
    expect([radio.parentNode, radio.getAttribute("name"), select.value, select.options.length]).toEqual([null, "r", "49", 50]);
    expect(refused.length).toBe(11);
    expect(refused.every((error) => error instanceof DomBudgetError)).toBe(true);
    select.value = "0"; // a new task has its own
    expect(select.value).toBe("0");
  });

  it("reports the walks to the meter, and a refusal there changes nothing", () => {
    const window = metered();
    const select = make(window, "select");
    for (const value of ["a", "b"]) select.appendChild(make(window, "option", { value }));
    connect(window, select);
    window.meter.fuel = window.meter.total;
    expect(() => (select.value = "b")).toThrow("out of fuel");
    window.meter.fuel = Infinity;
    expect(select.value).toBe("a");
  });
});

describe("receivers (CWE-843)", () => {
  it("refuses every borrowed accessor on the wrong element, changing nothing", () => {
    const window = env();
    const tags = ["input", "textarea", "select", "option", "button", "form", "div"];
    const elements = tags.map((tag) => connect(window, make(window, tag)));
    let tried = 0;
    for (const owner of elements.slice(0, 6)) {
      const prototype = Object.getPrototypeOf(owner);
      for (const name of Object.getOwnPropertyNames(prototype)) {
        const found = Object.getOwnPropertyDescriptor(prototype, name)!;
        if (name === "constructor") continue;
        for (const victim of elements) {
          if (Object.getPrototypeOf(victim) === prototype) continue;
          const before = [victim.attributes.length, victim.textContent, victim.childNodes.length];
          if (found.set) expect(() => found.set!.call(victim, "x")).toThrow(TypeError);
          if (found.get) expect(() => found.get!.call(victim)).toThrow(TypeError);
          if (typeof found.value === "function") expect(() => found.value.call(victim)).toThrow(TypeError);
          expect([victim.attributes.length, victim.textContent, victim.childNodes.length]).toEqual(before);
          tried++;
        }
      }
    }
    expect(tried > 200).toBe(true);
  });
});

describe("prototype keys (CWE-1321)", () => {
  it("treats them as plain text", () => {
    const window = env();
    for (const word of ["__proto__", "constructor", "toString"]) {
      const input = connect(window, make(window, "input", { type: word, name: word, id: word }));
      input.value = word;
      expect([input.type, input.value]).toEqual(["text", word]);
      const form = connect(window, make(window, "form", { id: `${word}-form` }));
      input.setAttribute("form", word);
      expect(input.form).toBe(null);
      input.setAttribute("form", `${word}-form`);
      expect(input.form).toBe(form);
      expect(new window.FormData(form).get(word)).toBe(word);
    }
    expect(({} as Record<string, unknown>).value).toBe(undefined);
    expect(Object.getPrototypeOf({})).toBe(Object.prototype);
  });
});

describe("no submission or navigation (CWE-94, CWE-918)", () => {
  it("fires `submit` and then does nothing, whatever the form says", () => {
    const window = env();
    const form = connect(window, make(window, "form", { action: "http://example.invalid/", method: "post" }));
    const button = form.appendChild(make(window, "button", { formaction: "javascript:ran=true" }));
    const input = form.appendChild(make(window, "input", { type: "image", src: "http://example.invalid/x" }));
    let submits = 0;
    form.addEventListener("submit", () => submits++);
    button.click();
    input.click();
    expect(submits).toBe(2);
    expect("submit" in form).toBe(false);
    expect("requestSubmit" in form).toBe(false);
    expect("action" in form).toBe(false);
  });
});

describe("error text (CWE-117)", () => {
  it("never carries what the page wrote", () => {
    const window = env({ maxValueBytes: 4 });
    const secret = "line\r\nforged";
    const file = make(window, "input", { type: "file" });
    const input = make(window, "input");
    for (const [act, kind] of [
      [() => (file.value = secret), DomError],
      [() => (input.value = secret), DomBudgetError],
      [() => new window.FormData(secret as never), TypeError],
    ] as const) {
      try {
        act();
        throw new Error("not refused");
      } catch (error) {
        expect(error instanceof kind).toBe(true);
        expect((error as Error).message.includes("forged")).toBe(false);
      }
    }
  });
});

describe("re-entrancy", () => {
  it("lets a listener set the value it is hearing about", () => {
    const window = env();
    const input = connect(window, make(window, "input"));
    let depth = 0;
    input.addEventListener("input", () => {
      input.value += "!";
      if (++depth < 3) input.dispatchEvent(new window.Event("input"));
    });
    input.value = "a";
    input.dispatchEvent(new window.Event("input"));
    expect(input.value).toBe("a!!!");
  });

  it("resets a form once, however often a listener asks", () => {
    const window = env();
    const form = connect(window, make(window, "form"));
    let resets = 0;
    form.addEventListener("reset", () => {
      resets++;
      form.reset();
    });
    form.reset();
    expect(resets).toBe(1);
  });

  it("refuses changes from inside the meter", () => {
    let during: (() => void) | undefined;
    const meter = { step: () => during?.() };
    const window = createDomEnvironment({ window: {}, meter });
    const input = connect(window, make(window, "input"));
    const area = connect(window, make(window, "textarea"));
    const select = connect(window, make(window, "select"));
    const option = select.appendChild(make(window, "option"));
    const form = connect(window, make(window, "form"));
    const refused: unknown[] = [];
    during = () => {
      during = undefined;
      for (const change of [
        () => (input.value = "x"),
        () => (area.value = "x"),
        () => (input.checked = true),
        () => (select.value = "x"),
        () => (option.selected = false),
        () => option.click(),
        () => form.reset(),
      ]) {
        try {
          change();
        } catch (error) {
          refused.push((error as Error).message);
        }
      }
    };
    select.value = ""; // its walk is reported to the meter
    expect(refused.length).toBe(7);
    expect([input.value, area.value, input.checked]).toEqual(["", "", false]);
  });

  it("keeps a throwing listener from leaving click() stuck", () => {
    const { errors, ...window } = reporting();
    const box = connect(window, make(window, "input", { type: "checkbox" }));
    box.addEventListener("input", () => {
      throw new Error("no");
    });
    box.click();
    box.click();
    expect([box.checked, errors.length]).toEqual([false, 2]);
  });
});
