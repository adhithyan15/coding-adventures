/**
 * CWE emulation for events (BR05 §8.1), each block labelled by the class it
 * emulates: CWE-20, 94/95, 117, 248, 367, 400, 674, 693, 770, 835, 843, 918,
 * 1321.
 *
 * Judged not applicable to events, and why:
 *
 * | CWE | why not here |
 * |---|---|
 * | 22, 73, 78, 89 | no filesystem, command or query |
 * | 79, 83, 116 | nothing is parsed or serialized until slice 6 |
 * | 352, 601 | no network, no navigation (CWE-918 below shows it) |
 * | 502 | nothing is deserialized; `detail` is kept as the reference given |
 * | 1333 | no regular expression: `tabindex` is read by a plain loop |
 * | 362 | single-threaded; a listener is re-entry (367, 835), not a race |
 */
import { assertProperty, describe, expect, fuzzTarget, Gen, it } from "@coding-adventures/test-bootstrap";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  createDomEnvironment,
  DEFAULT_DOM_ENV_BUDGET,
  DomBudgetError,
  DomError,
  DomRefusedError,
  resetDocument,
} from "../src/index.js";
import type { Event, HTMLInputElement } from "../src/index.js";
import { env, nest, reporting } from "./support.js";

const names = (errors: unknown[]): string[] =>
  errors.map((error) => (error instanceof DomBudgetError ? error.limit : (error as Error).name));

/** How many times a listener that dispatches to itself gets to run. */
function recursion(budget: { maxDispatchDepth?: number }): { calls: number; errors: string[] } {
  const made = reporting(budget);
  const body = made.document.body!;
  let calls = 0;
  body.addEventListener("go", () => {
    if (++calls < 100) body.dispatchEvent(new made.Event("go"));
  });
  body.dispatchEvent(new made.Event("go"));
  return { calls, errors: names(made.errors) };
}

describe("CWE-674 and CWE-835: a listener that dispatches", () => {
  it("is stopped at maxDispatchDepth, and the environment stays usable", () => {
    expect(recursion({})).toEqual({ calls: DEFAULT_DOM_ENV_BUDGET.maxDispatchDepth, errors: ["maxDispatchDepth"] });
    const made = reporting({ maxDispatchDepth: 2 });
    const body = made.document.body!;
    body.addEventListener("go", () => body.dispatchEvent(new made.Event("go")));
    body.dispatchEvent(new made.Event("go"));
    body.dispatchEvent(new made.Event("go"));
    expect(names(made.errors)).toEqual(["maxDispatchDepth", "maxDispatchDepth"]);
  });

  it("negative control: with the cap raised, the same listener goes on", () => {
    expect(recursion({ maxDispatchDepth: 1000 })).toEqual({ calls: 100, errors: [] });
  });

  it("refuses the event already in flight", () => {
    const made = reporting();
    const body = made.document.body!;
    body.addEventListener("go", (event: Event) => body.dispatchEvent(event));
    body.dispatchEvent(new made.Event("go"));
    expect(names(made.errors)).toEqual(["InvalidStateError"]);
  });

  it("bounds recursion through default actions and focus", () => {
    const made = reporting({ maxDispatchDepth: 8 });
    const body = made.document.body!;
    const box = body.appendChild(made.document.createElement("input")) as HTMLInputElement;
    box.setAttribute("type", "checkbox");
    const click = (): boolean => box.dispatchEvent(new made.MouseEvent("click"));
    let changes = 0;
    box.addEventListener("change", () => {
      changes++;
      click();
    });
    click();
    expect(names(made.errors)).toEqual(["maxDispatchDepth"]);
    expect(changes).toBeLessThanOrEqual(8);

    made.errors.length = 0;
    const a = body.appendChild(made.document.createElement("button"));
    const b = body.appendChild(made.document.createElement("button"));
    a.onfocus = () => b.focus();
    b.onfocus = () => a.focus();
    a.focus();
    expect(names(made.errors)).toEqual(["maxDispatchDepth"]);
    // Refused before anything moved: whoever held focus still does.
    expect([a, b].includes(made.document.activeElement as typeof a)).toBe(true);
    const held = made.document.activeElement as typeof a;
    const deep = reporting({ maxDispatchDepth: 1 });
    const button = deep.document.body!.appendChild(deep.document.createElement("button"));
    deep.document.body!.addEventListener("go", () => button.focus());
    deep.document.body!.dispatchEvent(new deep.Event("go"));
    expect([names(deep.errors), deep.document.activeElement === deep.document.body, held !== null]).toEqual([
      ["maxDispatchDepth"],
      true,
      true,
    ]);
  });

  it("cannot be looped by labels that name each other's contents", () => {
    const made = reporting();
    const body = made.document.body!;
    const element = (parent: typeof body, tag: string, attribute: string, value: string) => {
      const child = parent.appendChild(made.document.createElement(tag));
      child.setAttribute(attribute, value);
      return child;
    };
    const first = element(body, "label", "for", "one");
    const second = element(body, "label", "for", "two");
    element(first, "meter", "id", "two");
    element(second, "meter", "id", "one");
    first.dispatchEvent(new made.MouseEvent("click", { bubbles: true }));
    expect(made.errors).toEqual([]);
  });

  it("dispatches through a very deep path without recursion", () => {
    const made = reporting({ maxDepth: 20_000 });
    let node = made.document.body!;
    const top = node.appendChild(made.document.createElement("div"));
    node = top;
    for (let i = 0; i < 10_000; i++) node = node.appendChild(made.document.createElement("div"));
    let heard = 0;
    made.addEventListener("go", () => heard++);
    node.dispatchEvent(new made.Event("go", { bubbles: true }));
    expect([heard, made.errors.length]).toEqual([1, 0]);
  });
});

/**
 * A listener that dispatches to itself **twice** each time it runs, to
 * `maxDispatchDepth` levels: 2^depth - 1 dispatches if nothing else stops it.
 */
function doubling(budget: { maxDispatchDepth?: number; maxDispatchesPerTask?: number }): {
  calls: number[];
  errors: Set<string>;
} {
  const made = reporting(budget);
  const body = made.document.body!;
  let count = 0;
  body.addEventListener("go", () => {
    count++;
    body.dispatchEvent(new made.Event("go"));
    body.dispatchEvent(new made.Event("go"));
  });
  // Twice: each outermost dispatch begins its own count.
  const calls = [0, 1].map(() => {
    count = 0;
    body.dispatchEvent(new made.Event("go"));
    return count;
  });
  return { calls, errors: new Set(names(made.errors)) };
}

describe("CWE-400: a listener that dispatches twice", () => {
  it("is stopped at maxDispatchesPerTask, well short of 2^64", () => {
    const max = DEFAULT_DOM_ENV_BUDGET.maxDispatchesPerTask;
    const flood = doubling({});
    expect(flood.calls).toEqual([max, max]);
    expect(flood.errors.has("maxDispatchesPerTask")).toBe(true);
  });

  it("negative control: with that cap raised, only the depth stops it", () => {
    const flood = doubling({ maxDispatchDepth: 14, maxDispatchesPerTask: 100_000 });
    expect(flood.calls).toEqual([2 ** 14 - 1, 2 ** 14 - 1]);
    expect([...flood.errors]).toEqual(["maxDispatchDepth"]);
  });

  it("counts default actions in the task that caused them", () => {
    const made = reporting({ maxDispatchesPerTask: 1 });
    const body = made.document.body!;
    const label = body.appendChild(made.document.createElement("label"));
    label.appendChild(made.document.createElement("button")).setAttribute("type", "button");
    // The label's click fits; the click it sends to its control is the second.
    expect(() => label.dispatchEvent(new made.MouseEvent("click"))).toThrow("maxDispatchesPerTask");
    expect(body.dispatchEvent(new made.Event("go"))).toBe(true);
  });

  /** A checkbox click: its own dispatch, then `input` and `change`. */
  function tick(budget: { maxDispatchesPerTask?: number; maxWorkPerTask?: number }, type = "checkbox") {
    const made = reporting(budget);
    const box = made.document.body!.appendChild(made.document.createElement("input")) as HTMLInputElement;
    box.setAttribute("type", type);
    const heard: string[] = [];
    for (const name of ["click", "input", "change"]) box.addEventListener(name, () => heard.push(name));
    let error = "";
    try {
      box.dispatchEvent(new made.MouseEvent("click"));
    } catch (thrown) {
      error = (thrown as DomBudgetError).limit;
    }
    return { checked: box.checked, heard: heard.join(), error };
  }

  it("toggles with both its events or not at all", () => {
    for (const type of ["checkbox", "radio"]) {
      expect(tick({ maxDispatchesPerTask: 2 }, type)).toEqual({
        checked: false,
        heard: "",
        error: "maxDispatchesPerTask",
      });
    }
  });

  it("negative control: with room for three, it completes", () => {
    const done = { checked: true, heard: "click,input,change", error: "" };
    expect(tick({ maxDispatchesPerTask: 3 })).toEqual(done);
  });

  it("keeps the room it took when work runs out, or listeners take the rest", () => {
    // The click costs 11: path 5, the walk for a fieldset 3, its listener 3.
    // Everything `input` and `change` do is past the cap.
    expect(tick({ maxWorkPerTask: 11 })).toEqual({ checked: true, heard: "click,input,change", error: "" });
    const made = reporting({ maxDispatchesPerTask: 3 });
    const box = made.document.body!.appendChild(made.document.createElement("input")) as HTMLInputElement;
    box.setAttribute("type", "checkbox");
    let changes = 0;
    box.addEventListener("click", () => box.dispatchEvent(new made.Event("greedy")));
    box.addEventListener("change", () => changes++);
    box.dispatchEvent(new made.MouseEvent("click"));
    expect([box.checked, changes, names(made.errors)]).toEqual([true, 1, ["maxDispatchesPerTask"]]);
  });

  it("refuses a focus change before it moves anything", () => {
    const made = reporting({ maxDispatchesPerTask: 1 });
    const body = made.document.body!;
    const button = body.appendChild(made.document.createElement("button"));
    body.addEventListener("go", () => button.focus());
    body.dispatchEvent(new made.Event("go"));
    expect(names(made.errors)).toEqual(["maxDispatchesPerTask"]);
    expect(made.document.activeElement).toBe(body);
  });
});

/**
 * One listener that clicks a label 1,000 times. The label names a control that
 * is not there, so each click searches the whole tree.
 */
function search(budget: { maxWorkPerTask?: number }): { clicks: number; work: number; errors: string[] } {
  const errors: unknown[] = [];
  let work = 0;
  const made = createDomEnvironment({
    window: {},
    budget,
    meter: { step: (amount) => (work += amount) },
    reportError: (error) => errors.push(error),
  });
  const { document } = made;
  const body = document.body!;
  for (let i = 0; i < 20_000; i++) body.appendChild(document.createElement("div"));
  const label = body.appendChild(document.createElement("label"));
  label.setAttribute("for", "missing");
  let clicks = 0;
  document.addEventListener("go", () => {
    for (let i = 0; i < 1000; i++) {
      // Carrying on after a refusal buys no more walks.
      try {
        label.dispatchEvent(new made.MouseEvent("click"));
        clicks++;
      } catch (error) {
        errors.push(error);
      }
    }
  });
  const before = work;
  document.dispatchEvent(new made.Event("go"));
  return { clicks, work: work - before, errors: [...new Set(names(errors))] };
}

describe("CWE-400 and CWE-407: walking a large tree again and again", () => {
  it("is stopped at maxWorkPerTask, and stops costing", () => {
    const max = DEFAULT_DOM_ENV_BUDGET.maxWorkPerTask;
    const run = search({});
    expect(run.clicks).toBeLessThan(500);
    // One walk past the cap at most; the refused clicks do no work.
    expect(run.work).toBeLessThan(max + 25_000);
    expect(run.errors).toEqual(["maxWorkPerTask"]);
  });

  it("negative control: with the cap raised, every click searches the tree", () => {
    const run = search({ maxWorkPerTask: 100_000_000 });
    expect([run.clicks, run.errors]).toEqual([1000, []]);
    expect(run.work).toBeGreaterThan(20_000_000);
  });

  it("starts again with each task, and counts nothing outside one", () => {
    const made = reporting({ maxWorkPerTask: 10 });
    const body = made.document.body!;
    let node = body;
    for (let i = 0; i < 4; i++) node = node.appendChild(made.document.createElement("div"));
    for (let i = 0; i < 20; i++) expect(node.dispatchEvent(new made.Event("go"))).toBe(true);
    for (let i = 0; i < 40; i++) body.appendChild(made.document.createElement("i"));
    expect(body.childNodes[30]).toBeDefined();
    expect(() => body.dispatchEvent(new made.MouseEvent("click"))).not.toThrow();
    body.setAttribute("class", "a long enough list of class names");
    body.addEventListener("go", () => body.classList.length);
    body.dispatchEvent(new made.Event("go"));
    expect(names(made.errors)).toEqual(["maxWorkPerTask"]);
  });

  it("charges the walks for a form, a radio group and a fieldset", () => {
    let work = 0;
    const made = createDomEnvironment({ window: {}, meter: { step: (amount) => (work += amount) } });
    const { document } = made;
    const form = document.body!.appendChild(document.createElement("form"));
    const set = form.appendChild(document.createElement("fieldset"));
    set.setAttribute("disabled", "");
    for (let i = 0; i < 1000; i++) set.appendChild(document.createElement("i"));
    const legend = set.appendChild(document.createElement("legend"));
    const button = legend.appendChild(document.createElement("button"));
    const click = (): number => {
      const before = work;
      button.dispatchEvent(new made.MouseEvent("click"));
      return work - before;
    };
    let submits = 0;
    form.addEventListener("submit", () => submits++, true);
    const first = click();
    expect(first).toBeGreaterThan(1000);
    // The first legend is remembered until the children change.
    expect(click()).toBeLessThan(100);
    set.appendChild(document.createElement("i"));
    expect(click()).toBeGreaterThan(1000);
    expect(submits).toBe(3);
    // Another legend in front takes over, and the button is disabled.
    set.insertBefore(document.createElement("legend"), set.firstChild);
    click();
    expect(submits).toBe(3);
    const radio = form.appendChild(document.createElement("input")) as HTMLInputElement;
    radio.setAttribute("type", "radio");
    radio.setAttribute("name", "n");
    // Only a checked rival whose form must be looked up needs the tree walked.
    const far = document.body!.appendChild(document.createElement("input")) as HTMLInputElement;
    for (const [name, value] of [["type", "radio"], ["name", "n"], ["form", "nowhere"]]) far.setAttribute(name, value);
    far.checked = true;
    const before = work;
    radio.checked = true;
    expect(work - before).toBeGreaterThan(1000);
  });
});

describe("LOW-4: a focus change happens whole or not at all", () => {
  function move(maxDispatchesPerTask: number, inListener: boolean): { active: string; heard: string; errors: string[] } {
    const made = reporting({ maxDispatchesPerTask });
    const { document } = made;
    const body = document.body!;
    const [a, b] = ["a", "b"].map((id) => {
      const button = body.appendChild(document.createElement("button"));
      button.id = id;
      return button;
    });
    a.focus();
    const heard: string[] = [];
    for (const type of ["blur", "focusout", "focus", "focusin"]) {
      document.addEventListener(type, () => heard.push(type), true);
    }
    const errors: unknown[] = [];
    try {
      if (inListener) {
        body.addEventListener("go", () => b.focus());
        body.dispatchEvent(new made.Event("go"));
      } else b.focus();
    } catch (error) {
      errors.push(error);
    }
    return {
      active: (document.activeElement as typeof a).id,
      heard: heard.join(),
      errors: names([...errors, ...made.errors]),
    };
  }

  it("is refused before any event when there is not room for all of them", () => {
    expect(move(2, false)).toEqual({ active: "a", heard: "", errors: ["maxDispatchesPerTask"] });
    expect(move(4, true)).toEqual({ active: "a", heard: "", errors: ["maxDispatchesPerTask"] });
  });

  it("negative control: with room for all, it completes", () => {
    const done = { active: "b", heard: "blur,focusout,focus,focusin", errors: [] };
    expect(move(4, false)).toEqual(done);
    expect(move(5, true)).toEqual(done);
  });

  it("keeps its room when its own listeners use up the rest, or the work", () => {
    for (const budget of [{ maxDispatchesPerTask: 4 }, { maxWorkPerTask: 3 }]) {
      const made = reporting(budget);
      const { document } = made;
      const a = document.body!.appendChild(document.createElement("button"));
      const b = document.body!.appendChild(document.createElement("button"));
      a.focus();
      let ins = 0;
      a.onblur = () => document.dispatchEvent(new made.Event("greedy"));
      b.addEventListener("focusin", () => ins++);
      b.focus();
      expect([document.activeElement === b, ins, made.errors.length]).toEqual([true, 1, 1]);
      b.blur();
      expect(document.activeElement).toBe(document.body);
    }
  });
});

describe("CWE-770: aborted listeners give their places back (LOW-2)", () => {
  const TYPES = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];

  /** Fill ten types from one signal, abort it or not, then add ten more. */
  function refill(abort: boolean, budget: object, targets: "one" | "many" | "window"): string {
    const made = env(budget);
    const { document } = made;
    const signal = { aborted: false };
    const place = (i: number): { addEventListener: typeof made.addEventListener } => {
      if (targets === "window") return made;
      if (targets === "one") return document.body!;
      return document.body!.childNodes[i] as InstanceType<typeof made.HTMLElement>;
    };
    for (let i = 0; i < 10; i++) document.body!.appendChild(document.createElement("div"));
    TYPES.forEach((type, i) => place(i).addEventListener(type, () => {}, { signal }));
    signal.aborted = abort;
    try {
      TYPES.forEach((type, i) => place(9 - i).addEventListener(`new-${type}`, () => {}));
    } catch (error) {
      return (error as DomBudgetError).limit;
    }
    return "all taken";
  }

  it("on one target, one tree and the window", () => {
    expect(refill(true, { maxListenersPerTarget: 10 }, "one")).toBe("all taken");
    expect(refill(true, { maxListeners: 10 }, "many")).toBe("all taken");
    expect(refill(true, { maxListeners: 10 }, "window")).toBe("all taken");
  });

  it("negative control: live listeners keep theirs", () => {
    expect(refill(false, { maxListenersPerTarget: 10 }, "one")).toBe("maxListenersPerTarget");
    expect(refill(false, { maxListeners: 10 }, "many")).toBe("maxListeners");
    expect(refill(false, { maxListeners: 10 }, "window")).toBe("maxListeners");
  });

  it("before refusing a move", () => {
    const made = env({ maxListeners: 2 });
    const { document } = made;
    const signal = { aborted: false };
    const moved = document.createElement("div");
    moved.addEventListener("a", () => {}, { signal });
    document.body!.addEventListener("a", () => {}, { signal });
    document.body!.addEventListener("b", () => {});
    expect(() => document.body!.appendChild(moved)).toThrow("maxListeners");
    signal.aborted = true;
    expect(() => document.body!.appendChild(moved)).not.toThrow();
  });
});

describe("the reporter's error when the task fails too", () => {
  /** One listener's error is mis-reported, then `fail` ends the dispatch. */
  function failing(fail: () => never): unknown {
    let stop = false;
    let reports = 0;
    const made = createDomEnvironment({
      window: {},
      meter: { step: () => (stop ? fail() : undefined) },
      reportError: () => {
        throw new Error(`report ${++reports}`);
      },
    });
    const body = made.document.body!;
    const broken = (): void => {
      throw new Error("listener");
    };
    body.addEventListener("go", broken);
    body.addEventListener("go", () => broken());
    made.document.addEventListener("go", () => (stop = true));
    body.addEventListener("go", () => {}, { once: true });
    made.addEventListener("go", () => {});
    try {
      body.dispatchEvent(new made.Event("go", { bubbles: true }));
    } catch (error) {
      return error;
    }
    return "nothing thrown";
  }
  const message = (error: unknown): unknown => ((error as Error).cause as Error | undefined)?.message;

  it("is the cause of the task's error, the first one if several", () => {
    const own = new Error("out of fuel");
    const thrown = failing(() => {
      throw own;
    });
    expect([thrown === own, message(thrown)]).toEqual([true, "report 1"]);
  });

  it("leaves alone a cause already there, and what cannot take one", () => {
    const caused = new Error("x", { cause: new Error("earlier") });
    expect(
      message(
        failing(() => {
          throw caused;
        }),
      ),
    ).toBe("earlier");
    for (const value of [Object.freeze(new Error("frozen")), "a string", null]) {
      const thrown = failing(() => {
        throw value;
      });
      expect(thrown === value).toBe(true);
    }
  });
});

describe("CWE-400: a refused add does not keep sweeping", () => {
  /** Fill a tree with `size` listeners, then count what two refused adds cost. */
  function refusals(signalled: boolean): [number, number] {
    let work = 0;
    const size = 200;
    const made = createDomEnvironment({
      window: {},
      budget: { maxListeners: size },
      meter: { step: (amount) => (work += amount) },
    });
    const body = made.document.body!;
    const signal = { aborted: false };
    for (let i = 0; i < size; i++) {
      const div = body.appendChild(made.document.createElement("div"));
      div.addEventListener("a", () => {}, signalled ? { signal } : undefined);
    }
    return [0, 1].map(() => {
      const before = work;
      expect(() => body.addEventListener("b", () => {})).toThrow("maxListeners");
      return work - before;
    }) as [number, number];
  }

  it("costs nothing where no listener has a signal", () => {
    expect(refusals(false)).toEqual([0, 0]);
  });

  it("counts every node visited and listener asked where signals are live", () => {
    // The document, html, body and 200 divs, and 200 listeners, each time: an
    // abort cannot be noticed without asking.
    expect(refusals(true)).toEqual([403, 403]);
  });
});

describe("CWE-843: the checkedness setter", () => {
  it("refuses a forged input before it touches any radio", () => {
    const made = env();
    const radios = [0, 1].map(() => {
      const radio = made.document.body!.appendChild(made.document.createElement("input")) as HTMLInputElement;
      radio.setAttribute("type", "radio");
      radio.setAttribute("name", "n");
      return radio;
    });
    radios[0].checked = true;
    const forged = made.document.body!.appendChild(made.document.createElement("div"));
    forged.setAttribute("type", "radio");
    forged.setAttribute("name", "n");
    const set = Object.getOwnPropertyDescriptor(made.HTMLInputElement.prototype, "checked")!.set!;
    expect(() => set.call(forged, true)).toThrow(TypeError);
    expect(radios[0].checked).toBe(true);
  });
});

describe("CWE-770 and CWE-400: listener floods", () => {
  /** How many of `count` distinct listeners a target takes. */
  function accepted(budget: { maxListenersPerTarget?: number; maxListeners?: number }, count: number): [number, string] {
    const made = env(budget);
    const targets = [made.document, made.document.body!];
    let taken = 0;
    try {
      for (let i = 0; i < count; i++) {
        targets[0].addEventListener(`t${i % 3}`, () => {});
        taken++;
      }
    } catch (error) {
      return [taken, (error as DomBudgetError).limit];
    }
    return [taken, "all"];
  }

  it("bounds listeners per target, whatever their type", () => {
    const max = DEFAULT_DOM_ENV_BUDGET.maxListenersPerTarget;
    expect(accepted({}, max + 1)).toEqual([max, "maxListenersPerTarget"]);
  });

  it("negative control: with the cap raised, the same flood is taken", () => {
    const max = DEFAULT_DOM_ENV_BUDGET.maxListenersPerTarget;
    expect(accepted({ maxListenersPerTarget: max + 1 }, max + 1)).toEqual([max + 1, "all"]);
  });

  it("bounds the listeners of one tree, and gives places back", () => {
    const made = env({ maxListeners: 3 });
    const { document } = made;
    const body = document.body!;
    const listen = (): void => {};
    document.addEventListener("a", listen);
    document.head!.addEventListener("a", listen);
    body.addEventListener("a", listen, { once: true });
    expect(() => body.addEventListener("b", listen)).toThrow("maxListeners");
    expect(() => (body.onclick = listen)).toThrow("maxListeners");
    expect(body.onclick).toBeNull();
    body.addEventListener("a", listen, { once: true }); // a duplicate takes no place
    body.dispatchEvent(new made.Event("a")); // once: the place comes back
    body.onclick = listen;
    expect(() => body.addEventListener("b", listen)).toThrow("maxListeners");
    body.onclick = null;
    expect(() => body.addEventListener("b", listen)).not.toThrow();
  });

  it("does not let trees that were dropped count against new ones", () => {
    const made = env({ maxListeners: 4 });
    const body = made.document.body!;
    const root = (): InstanceType<typeof made.HTMLElement> => {
      const div = made.document.createElement("div");
      for (const type of ["a", "b", "c", "d"]) div.addEventListener(type, () => {});
      return div;
    };
    for (let i = 0; i < 100; i++) {
      const div = body.appendChild(root());
      expect(() => div.addEventListener("e", () => {})).toThrow("maxListeners");
      if (i % 2 === 0) body.removeChild(div);
      else body.textContent = "";
    }
    // A detached tree keeps its own count, and is still full.
    const kept = body.appendChild(root());
    body.removeChild(kept);
    expect(() => kept.addEventListener("e", () => {})).toThrow("maxListeners");
    expect(() => body.addEventListener("e", () => {})).not.toThrow();
  });

  it("carries a subtree's count when it moves, and refuses a tree with too many", () => {
    const made = env({ maxListeners: 3 });
    const { document } = made;
    const body = document.body!;
    const listen = (): void => {};
    const div = document.createElement("div");
    const inner = div.appendChild(document.createElement("i"));
    inner.addEventListener("a", listen);
    inner.addEventListener("b", listen);
    body.addEventListener("a", listen);
    body.addEventListener("b", listen);
    expect(() => body.appendChild(div)).toThrow("maxListeners");
    expect([div.parentNode, body.childNodes.length]).toEqual([null, 0]);
    body.removeEventListener("b", listen);
    body.appendChild(div);
    expect(() => document.head!.addEventListener("a", listen)).toThrow("maxListeners");
    // Moving within the tree adds nothing; leaving it takes the count along.
    document.head!.appendChild(inner);
    div.appendChild(inner);
    div.removeChild(inner);
    body.addEventListener("b", listen);
    body.addEventListener("c", listen);
    expect(() => body.appendChild(inner)).toThrow("maxListeners");
    inner.removeEventListener("a", listen);
    inner.removeEventListener("b", listen);
    expect(() => body.appendChild(inner)).not.toThrow();
  });

  it("counts the window's listeners on their own", () => {
    const made = env({ maxListeners: 2 });
    made.document.addEventListener("a", () => {});
    made.document.addEventListener("b", () => {});
    made.addEventListener("a", () => {});
    made.addEventListener("b", () => {});
    expect(() => made.addEventListener("c", () => {})).toThrow("maxListeners");
  });

  it("bounds the length of a type it stores", () => {
    const { document } = env({ maxNameBytes: 8 });
    expect(() => document.addEventListener("x".repeat(9), () => {})).toThrow("maxNameBytes");
    document.removeEventListener("x".repeat(1_000_000), () => {});
  });
});

/** Where a dispatch from `button` goes while its first listener tears the tree apart. */
function journey(mutate: boolean): { seen: string[]; live: string[] } {
  const made = reporting();
  const { div, p, button } = nest(made);
  const seen: string[] = [];
  const live: string[] = [];
  const other = made.document.body!.appendChild(made.document.createElement("section"));
  button.addEventListener("go", () => {
    if (mutate) other.appendChild(button);
    // What a walk that read parents as it went would now visit.
    for (let at = button.parentNode; at !== null; at = at.parentNode) live.push(at.nodeName);
  });
  for (const node of [p, div, other, made.document.body!]) {
    node.addEventListener("go", () => seen.push(node.nodeName));
  }
  button.dispatchEvent(new made.Event("go", { bubbles: true }));
  return { seen, live };
}

describe("CWE-367: a listener that changes the tree", () => {
  it("does not change where the event goes", () => {
    expect(journey(true).seen).toEqual(["P", "DIV", "BODY"]);
  });

  it("negative control: a live walk of the same tree would have gone elsewhere", () => {
    const moved = journey(true);
    expect(moved.live.slice(0, 2)).toEqual(["SECTION", "BODY"]);
    expect(journey(false).live.slice(0, 3)).toEqual(["P", "DIV", "BODY"]);
  });

  it("property: any removals and moves leave the order as it was at the start", () => {
    assertProperty(
      Gen.list(0, 6, Gen.list(2, 2, Gen.u8())),
      (moves) => {
        const made = reporting();
        const { div, p, button } = nest(made);
        const nodes = [button, p, div, made.document.body!];
        const seen: number[] = [];
        nodes.forEach((node, i) => node.addEventListener("go", () => seen.push(i)));
        button.addEventListener(
          "go",
          () => {
            for (const [a, b] of moves) {
              const moved = nodes[Number(a) % 3];
              try {
                if (Number(b) % 2 === 0) moved.parentNode?.removeChild(moved);
                else made.document.body!.appendChild(moved);
              } catch (error) {
                if (!(error instanceof DomError)) throw error;
              }
            }
          },
          true,
        );
        button.dispatchEvent(new made.Event("go", { bubbles: true }));
        return seen.join() === "0,1,2,3" && made.errors.length === 0;
      },
      { numTests: 200, seed: 0x367n },
    );
  });
});

describe("CWE-248: a listener that throws", () => {
  it("does not stop the dispatch, and every error is reported", () => {
    const made = reporting();
    const { p, button } = nest(made);
    const first = new Error("one");
    let reached = 0;
    button.addEventListener("go", () => {
      throw first;
    });
    button.onclick = () => {
      throw null;
    };
    p.addEventListener("go", () => reached++);
    button.dispatchEvent(new made.Event("go", { bubbles: true }));
    button.dispatchEvent(new made.Event("click"));
    expect(reached).toBe(1);
    expect(made.errors).toEqual([first, null]);
  });

  /** Run a fixture as its own `node --test` run; true if it passed. */
  function passes(fixture: string): boolean {
    const { NODE_TEST_CONTEXT, NODE_V8_COVERAGE, ...environment } = process.env;
    const file = new URL(`./fixtures/${fixture}`, import.meta.url);
    try {
      execFileSync(process.execPath, ["--test", fileURLToPath(file)], { env: environment, stdio: "pipe" });
      return true;
    } catch {
      return false;
    }
  }

  it("turns the run red by default (negative control)", () => {
    expect(passes("listener-quiet.js")).toBe(true);
    expect(passes("listener-throws.js")).toBe(false);
  });
});

describe("CWE-94 and CWE-95: no string becomes code", () => {
  it("refuses string listeners, ignores string handlers and on* attributes", () => {
    const made = reporting();
    const probe = { ran: false };
    const button = made.document.body!.appendChild(made.document.createElement("button"));
    Object.assign(button, { probe });
    expect(() => button.addEventListener("click", "this.probe.ran = true" as never)).toThrow(TypeError);
    button.setAttribute("onclick", "this.probe.ran = true");
    button.onclick = "this.probe.ran = true" as never;
    expect(button.onclick).toBeNull();
    button.onclick = () => {};
    button.onclick = "this.probe.ran = true" as never;
    expect(button.onclick).toBeNull();
    button.dispatchEvent(new made.MouseEvent("click"));
    expect([probe.ran, made.errors.length]).toEqual([false, 0]);
  });
});

describe("CWE-918: default actions go nowhere", () => {
  it("an anchor click and a submission change nothing and call nothing", () => {
    const window = {};
    const made = createDomEnvironment({ window });
    const body = made.document.body!;
    const link = body.appendChild(made.document.createElement("a"));
    link.setAttribute("href", "javascript:ran=true");
    const form = body.appendChild(made.document.createElement("form"));
    form.setAttribute("action", "http://169.254.169.254/latest/meta-data/");
    const button = form.appendChild(made.document.createElement("button"));
    button.setAttribute("formaction", "javascript:ran=true");
    for (const target of [link, button]) {
      expect(target.dispatchEvent(new made.MouseEvent("click", { bubbles: true, cancelable: true }))).toBe(true);
    }
    expect(Object.keys(window)).toEqual([]);
  });
});

const HOSTILE = ["__proto__", "constructor", "prototype", "toString", "hasOwnProperty"];

describe("CWE-1321: dictionaries and types", () => {
  it("reads own properties only", () => {
    const made = reporting();
    const inherited = Object.create({ bubbles: true, cancelable: true, detail: 1, key: "x", once: true, capture: true });
    const event = new made.CustomEvent("x", inherited);
    expect([event.bubbles, event.cancelable, event.detail]).toEqual([false, false, null]);
    expect(new made.KeyboardEvent("x", inherited).key).toBe("");
    let calls = 0;
    made.document.body!.addEventListener("x", () => calls++, inherited);
    made.document.body!.dispatchEvent(new made.Event("x"));
    made.document.body!.dispatchEvent(new made.Event("x"));
    expect(calls).toBe(2);
    // An inherited option is not an option of the environment either.
    const options = Object.assign(Object.create({ reportError: 1 }), { window: {} }) as { window: object };
    expect(() => createDomEnvironment(options)).not.toThrow();
  });

  it("treats prototype member names as ordinary types and keeps `detail` unmerged", () => {
    const made = reporting();
    const body = made.document.body!;
    let calls = 0;
    for (const type of HOSTILE) {
      body.addEventListener(type, () => calls++);
      body.dispatchEvent(new made.Event(type));
    }
    const detail = JSON.parse('{"__proto__": {"polluted": 1}}') as object;
    const event = new made.CustomEvent("x", { detail });
    body.dispatchEvent(event);
    expect([calls, event.detail === detail]).toEqual([HOSTILE.length, true]);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });
});

describe("CWE-843: forged and foreign objects", () => {
  it("refuses anything that is not a dom-env event", () => {
    const made = env();
    const forged = [Object.create(made.Event.prototype), new globalThis.Event("x"), { type: "click" }, null, "click"];
    for (const event of forged) {
      expect(() => made.document.dispatchEvent(event as never)).toThrow(TypeError);
      expect(() => made.dispatchEvent(event as never)).toThrow(TypeError);
    }
  });

  it("refuses a target that is not one", () => {
    const made = env();
    const forged = Object.create(made.HTMLElement.prototype) as InstanceType<typeof made.HTMLElement>;
    expect(() => forged.addEventListener("x", () => {})).toThrow(TypeError);
    expect(() => forged.dispatchEvent(new made.Event("x"))).toThrow(TypeError);
    expect(() => forged.focus()).toThrow(TypeError);
    // The class nodes are built on is still not constructible from outside.
    let at = made.HTMLElement.prototype as object;
    while (Object.getPrototypeOf(at) !== Object.prototype) at = Object.getPrototypeOf(at);
    expect(() => Reflect.construct((at as { constructor: new () => object }).constructor, [])).toThrow("Illegal constructor");
  });

  it("refuses an event or a target that belongs to another environment", () => {
    const one = env();
    const two = env();
    const event = new one.Event("x");
    one.document.dispatchEvent(event);
    expect(() => two.document.dispatchEvent(event)).toThrow("WrongDocumentError");
    for (const foreign of [
      new two.MouseEvent("x", { relatedTarget: one.document.body }),
      new two.FocusEvent("x", { relatedTarget: one.document }),
      new two.SubmitEvent("x", { submitter: one.document.body }),
    ]) {
      expect(() => two.document.dispatchEvent(foreign)).toThrow("WrongDocumentError");
    }
  });
});

describe("CWE-693: an instance cannot steer dispatch or activation", () => {
  const shadow = (object: object, member: string, value: unknown): void => {
    Object.defineProperty(object, member, { get: () => value, configurable: true });
  };

  it("ignores shadowed event getters and node members", () => {
    const made = reporting();
    const { p, button } = nest(made);
    const box = button.appendChild(made.document.createElement("input")) as HTMLInputElement;
    box.setAttribute("type", "checkbox");
    shadow(box, "parentNode", null);
    shadow(box, "localName", "div");
    shadow(box, "getAttribute", () => "text");
    let heard = 0;
    p.addEventListener("click", () => heard++);
    const event = new made.MouseEvent("click", { cancelable: true, bubbles: true });
    shadow(event, "bubbles", false);
    shadow(event, "type", "other");
    shadow(event, "defaultPrevented", true);
    box.dispatchEvent(event);
    expect([heard, box.checked]).toEqual([1, true]);
  });

  it("reads attributes from the store, not from a shadowed Attr", () => {
    const made = env({ maxTreeBytes: 10 });
    const box = made.document.body!.appendChild(made.document.createElement("input")) as HTMLInputElement;
    box.setAttribute("type", "radio");
    const type = box.getAttributeNode("type")!;
    shadow(type, "value", "");
    shadow(type, "name", "other");
    expect(box.getAttribute("type")).toBe("radio");
    box.dispatchEvent(new made.MouseEvent("click"));
    expect(box.checked).toBe(true);
    // The byte count cannot be talked down either.
    expect(() => box.setAttribute("a", "12345")).toThrow(DomBudgetError);
    box.removeAttribute("type");
    expect(box.hasAttribute("type")).toBe(false);
    box.setAttribute("a", "123456789");
    expect(() => box.setAttribute("b", "")).toThrow(DomBudgetError);
  });
});

describe("the meter cannot change listeners, focus or checkedness", () => {
  it("refuses each from inside a step", () => {
    let meddle: (() => void) | null = null;
    const made = createDomEnvironment({ window: {}, meter: { step: () => meddle?.() } });
    const { document } = made;
    const body = document.body!;
    const box = body.appendChild(document.createElement("input")) as HTMLInputElement;
    const form = body.appendChild(document.createElement("form")) as InstanceType<typeof made.HTMLFormElement>;
    const listen = (): void => {};
    const changes: (() => unknown)[] = [
      () => body.addEventListener("x", listen),
      () => body.removeEventListener("x", listen),
      () => (body.onclick = listen),
      () => body.dispatchEvent(new made.Event("x")),
      () => box.focus(),
      () => box.blur(),
      () => (box.checked = true),
      () => form.reset(),
      () => resetDocument(document),
    ];
    for (const change of changes) {
      meddle = change;
      expect(() => body.dispatchEvent(new made.Event("go"))).toThrow(DomRefusedError);
    }
    meddle = null;
    expect([box.checked, body.onclick, document.activeElement === body, body.childNodes.length]).toEqual([
      false,
      null,
      true,
      2,
    ]);
  });
});

describe("CWE-117 and CWE-20: hostile input and error text", () => {
  it("never echoes input", () => {
    const made = env({ maxNameBytes: 16 });
    const marker = "FORGED";
    const hostile = `x\r\n\u001b[31m${marker} <y>`;
    const body = made.document.body!;
    for (const attempt of [
      () => body.addEventListener(hostile, () => {}),
      () => body.addEventListener("x", hostile as never),
      () => body.addEventListener("x", () => {}, { signal: hostile as never }),
      () => body.dispatchEvent(hostile as never),
      () => new made.Event("x", hostile as never),
      () => new made.MouseEvent("x", { clientX: hostile as never }),
      () => new made.FocusEvent("x", { relatedTarget: hostile as never }),
      () => resetDocument(hostile as never),
    ]) {
      let message = "";
      try {
        attempt();
      } catch (error) {
        message = `${(error as Error).name}: ${(error as Error).message}`;
      }
      expect(message).not.toBe("");
      expect(message).not.toContain(marker);
    }
  });

  it("fuzz: bytes as types, options and attributes only ever give typed errors", () => {
    const decoder = new TextDecoder();
    const seeds = ["click", "__proto__", "reset", "submit", "focus", "a b<c"].map((s) => new TextEncoder().encode(s));
    const report = fuzzTarget(seeds, { maxIterations: 1000, seed: 0x1337n, maxInputLen: 48 }, (bytes) => {
      const word = decoder.decode(bytes);
      const made = reporting();
      const { button } = nest(made);
      try {
        button.setAttribute("type", word);
        button.setAttribute("tabindex", word);
        button.setAttribute("for", word);
        button.addEventListener(word, () => {}, bytes[0] as never);
        button.dispatchEvent(new made.MouseEvent(word, { bubbles: true }));
        button.dispatchEvent(new made.MouseEvent("click", { bubbles: true }));
        button.focus();
      } catch (error) {
        if (!(error instanceof DomBudgetError || error instanceof DomError)) {
          return { status: "crash", kind: (error as Error).name, frames: [] };
        }
      }
      return made.errors.length === 0 ? { status: "pass" } : { status: "crash", kind: "listener", frames: [] };
    });
    expect(report.crashes).toEqual([]);
    expect(report.clean).toBe(true);
  });
});
