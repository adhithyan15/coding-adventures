/** The window extras and the canvas (BR05 §7.5, slice 7). */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError, DomRefusedError, SVG_NAMESPACE } from "../src/index.js";
import type { DomEnvBudget } from "../src/index.js";
import { FakeScheduler } from "./fake-scheduler.js";
import { env, thrownBy } from "./support.js";

function framed(budget: Partial<DomEnvBudget> = {}): any {
  const scheduler = new FakeScheduler();
  const errors: unknown[] = [];
  const window = createDomEnvironment({ window: {}, budget, scheduler, reportError: (error) => errors.push(error) });
  return { window, scheduler, errors };
}

describe("window extras are inert", () => {
  it("has a navigator with a user agent and no clipboard, and a fixed location", () => {
    const window = env() as any;
    expect([Object.keys(window.navigator), window.navigator.clipboard, window.devicePixelRatio]).toEqual([["userAgent"], undefined, 1]);
    expect([window.location.href, window.location.origin, window.location.pathname]).toEqual(["http://localhost/", "http://localhost", "/"]);
    expect([Object.isFrozen(window.navigator), Object.isFrozen(window.location)]).toEqual([true, true]);
    expect(() => (window.location.href = "http://e/")).toThrow(TypeError);
    expect(() => (window.navigator.clipboard = {})).toThrow(TypeError);
  });

  it("matches no media query and calls no listener", () => {
    const window = env({ maxValueBytes: 64 }) as any;
    let called = 0;
    const list = window.matchMedia("(prefers-reduced-motion: reduce)");
    expect([list.matches, list.media, list.onchange]).toEqual([false, "(prefers-reduced-motion: reduce)", null]);
    list.addListener(() => called++);
    list.addEventListener("change", () => called++);
    list.onchange = () => called++;
    list.removeListener(() => {});
    list.removeEventListener("change", () => {});
    expect([list.onchange, called, Object.isFrozen(list)]).toEqual([null, 0, true]);
    expect(() => window.matchMedia("x".repeat(65))).toThrow("maxValueBytes");
  });

  it("reads all geometry it has as zero, and has no other", () => {
    const { document } = env() as any;
    const div = document.body.appendChild(document.createElement("div"));
    expect([div.clientWidth, document.createElementNS(SVG_NAMESPACE, "svg").clientWidth]).toEqual([0, 0]);
    expect(() => (div.clientWidth = 5)).toThrow(TypeError);
    for (const absent of ["clientHeight", "offsetWidth", "getBoundingClientRect", "scrollIntoView"]) {
      expect([absent, absent in div]).toEqual([absent, false]);
    }
  });

  it("has a canvas that draws nothing and keeps its size in attributes", () => {
    const window = env() as any;
    const canvas = window.document.createElement("canvas");
    expect([canvas.getContext("2d"), canvas.getContext("webgl"), canvas.width, canvas.height]).toEqual([null, null, 300, 150]);
    expect(() => canvas.getContext()).toThrow(TypeError);
    canvas.width = 640.9;
    canvas.height = "12";
    expect([canvas.getAttribute("width"), canvas.width, canvas.height]).toEqual(["640", 640, 12]);
    canvas.width = -1; // past the range: the default
    canvas.height = "no";
    expect([canvas.width, canvas.height, canvas.getAttribute("width")]).toEqual([300, 0, "300"]);
    for (const [written, read] of [["", 300], ["-5", 300], ["abc", 300], [" 7px", 7], ["-0", 0]] as const) {
      canvas.setAttribute("width", written);
      expect([written, canvas.width]).toEqual([written, read]);
    }
    canvas.setAttribute("height", "-2");
    expect(canvas.height).toBe(150);
  });

  it("CWE-843: proves the receiver of each canvas member", () => {
    const window = env() as any;
    const proto = window.HTMLCanvasElement.prototype;
    const div = window.document.createElement("div");
    expect(() => proto.getContext.call(div, "2d")).toThrow(TypeError);
    for (const member of ["width", "height"]) {
      const accessor = Object.getOwnPropertyDescriptor(proto, member)!;
      expect(() => accessor.get!.call(div)).toThrow(TypeError);
      expect(() => accessor.set!.call(div, 1)).toThrow(TypeError);
    }
    expect(div.hasAttribute("width")).toBe(false);
    const width = Object.getOwnPropertyDescriptor(window.Element.prototype, "clientWidth")!;
    expect(() => width.get!.call({})).toThrow(TypeError);
  });
});

describe("animation frames come from the injected scheduler", () => {
  it("runs a frame when the scheduler does, with its time", () => {
    const { window, scheduler } = framed();
    const seen: unknown[] = [];
    const first = window.requestAnimationFrame((time: number) => seen.push(["a", time]));
    const second = window.requestAnimationFrame((time: number) => seen.push(["b", time]));
    expect([first === second, typeof first, seen]).toEqual([false, "number", []]);
    scheduler.tick(16);
    expect(seen).toEqual([["a", 16], ["b", 16]]);
    window.cancelAnimationFrame(first); // already run: nothing to withdraw
    expect(scheduler.withdrawn).toBe(0);
  });

  it("withdraws a cancelled frame, and ignores it if run anyway", () => {
    const { window, scheduler } = framed();
    let ran = 0;
    const id = window.requestAnimationFrame(() => ran++);
    window.cancelAnimationFrame(id);
    window.cancelAnimationFrame(id);
    window.cancelAnimationFrame("nonsense");
    scheduler.tick(1);
    expect([ran, scheduler.withdrawn]).toEqual([0, 1]);
    expect(() => window.cancelAnimationFrame()).toThrow(TypeError);
  });

  it("CWE-248: reports a frame that throws, and runs a frame once", () => {
    const { window, scheduler, errors } = framed();
    let ran = 0;
    window.requestAnimationFrame(() => {
      ran++;
      throw new Error("frame");
    });
    const [job] = scheduler.frames;
    job(Number.NaN);
    job(2);
    expect([ran, String(errors[0]), errors.length]).toEqual([1, "Error: frame", 1]);
    let time = -1;
    window.requestAnimationFrame((at: number) => (time = at));
    scheduler.tick(Infinity);
    expect(time).toBe(0);
  });

  it("CWE-20: refuses what is not a callback, a scheduler's faults and no scheduler", () => {
    const { window, scheduler } = framed({ maxAnimationFrames: 1 });
    expect(() => window.requestAnimationFrame("x")).toThrow(TypeError);
    scheduler.fault = "throw";
    expect(() => window.requestAnimationFrame(() => {})).toThrow("no frames");
    scheduler.fault = "now";
    expect(() => window.requestAnimationFrame(() => {})).toThrow(DomRefusedError);
    scheduler.fault = null;
    window.requestAnimationFrame(() => {}); // none of those took the one place
    expect(() => (env() as any).requestAnimationFrame(() => {})).toThrow(DomRefusedError);
    const odd = createDomEnvironment({ window: {}, scheduler: { microtask() {}, frame: () => 1 as any } });
    expect(() => odd.requestAnimationFrame(() => {})).toThrow("must return a function");
  });

  it("CWE-770 and CWE-835: bounds frames that have not run", () => {
    const { window, scheduler } = framed({ maxAnimationFrames: 2 });
    let ran = 0;
    const again = (): void => {
      ran++;
      window.requestAnimationFrame(again); // a loop, one step per tick
    };
    window.requestAnimationFrame(again);
    scheduler.tick(1);
    scheduler.tick(2);
    expect(ran).toBe(2);
    window.requestAnimationFrame(() => {});
    const error = thrownBy(() => window.requestAnimationFrame(() => {})) as DomBudgetError;
    expect(error.limit).toBe("maxAnimationFrames");
    scheduler.tick(3);
    window.requestAnimationFrame(() => {});
  });

  it("gives the meter's caller no way to request or cancel", () => {
    let attempt: (() => void) | null = null;
    const caught: unknown[] = [];
    const scheduler = new FakeScheduler();
    const window = createDomEnvironment({
      window: {},
      scheduler,
      meter: {
        step: () => {
          const run = attempt;
          attempt = null;
          if (run !== null) caught.push(thrownBy(run));
        },
      },
    });
    for (const call of [() => window.requestAnimationFrame(() => {}), () => window.cancelAnimationFrame(1)]) {
      attempt = call;
      window.document.body!.classList.add("a");
      window.document.body!.classList.contains("a");
    }
    expect([caught.length > 0, caught.every((error) => error instanceof DomRefusedError)]).toEqual([true, true]);
  });
});

describe("what the pilot's libraries read", () => {
  it("has node type constants that cannot change", () => {
    const window = env() as any;
    const div = window.document.createElement("div");
    expect([div.ELEMENT_NODE, div.TEXT_NODE, div.COMMENT_NODE, div.DOCUMENT_NODE, div.DOCUMENT_FRAGMENT_NODE]).toEqual([1, 3, 8, 9, 11]);
    expect([window.Node.ELEMENT_NODE, window.Node.TEXT_NODE, div.nodeType === div.ELEMENT_NODE]).toEqual([1, 3, true]);
    expect(Reflect.set(div, "ELEMENT_NODE", 2)).toBe(false);
  });

  it("lists element children, live, and charges for the listing", () => {
    const { document } = env() as any;
    const div = document.createElement("div");
    const children = div.children;
    expect([children.length, children === div.children]).toEqual([0, true]);
    const p = div.appendChild(document.createElement("p"));
    div.appendChild(document.createTextNode("x"));
    const i = div.appendChild(document.createElement("i"));
    expect([children.length, children[0] === p, children.item(1) === i, [...children].length]).toEqual([2, true, true, 2]);
    div.removeChild(p);
    expect([children.length, children[0] === i]).toEqual([1, true]);
    expect([document.children.length, document.children[0] === document.documentElement]).toEqual([1, true]);
  });
});

describe("new EventTarget()", () => {
  it("makes a target of its own that listens and dispatches", () => {
    const window = env() as any;
    const target = new window.EventTarget();
    const seen: unknown[] = [];
    target.addEventListener("x", function (this: unknown, event: any) {
      seen.push(this === target, event.target === target, event.currentTarget === target);
    });
    expect(target.dispatchEvent(new window.Event("x", { bubbles: true }))).toBe(true);
    expect(seen).toEqual([true, true, true]);
    expect([target instanceof window.EventTarget, window.document.body instanceof window.EventTarget]).toEqual([true, true]);
    expect(() => window.EventTarget()).toThrow("use new");
  });

  it("may be extended", () => {
    const window = env() as any;
    class Emitter extends window.EventTarget {
      count = 0;
    }
    const emitter = new Emitter() as any;
    emitter.addEventListener("x", () => emitter.count++);
    emitter.dispatchEvent(new window.Event("x"));
    expect([emitter.count, emitter instanceof Emitter, emitter instanceof window.EventTarget]).toEqual([1, true, true]);
  });

  it("has the budgets and the brand of its own environment", () => {
    const window = env({ maxListenersPerTarget: 2 }) as any;
    const target = new window.EventTarget();
    target.addEventListener("x", () => {});
    target.addEventListener("x", () => {});
    expect(() => target.addEventListener("x", () => {})).toThrow("maxListenersPerTarget");
    const other = env() as any;
    const event = new window.Event("y");
    new window.EventTarget().dispatchEvent(event);
    expect(() => new other.EventTarget().dispatchEvent(event)).toThrow("WrongDocumentError");
  });
});

describe("an injected FormData", () => {
  class Host {
    readonly list: [string, string][] = [];
    append(name: string, value: string): void {
      this.list.push([name, value]);
    }
  }

  function form(): any {
    const window = createDomEnvironment({ window: {}, FormData: Host }) as any;
    const { document } = window;
    const element = document.body.appendChild(document.createElement("form"));
    element.innerHTML = '<input name="a" value="1"><button name="b" value="2">go</button>';
    return { window, element };
  }

  it("is what a form is read into, with the submitter's entry", () => {
    const { window, element } = form();
    const data = new window.FormData(element, element.querySelector("button"));
    expect([data instanceof Host, data instanceof window.FormData, data.list]).toEqual([true, true, [["a", "1"], ["b", "2"]]]);
    const empty = new window.FormData();
    expect([empty instanceof Host, empty.list]).toEqual([true, []]);
  });

  it("makes nothing from what is not a form, and needs new", () => {
    const { window, element } = form();
    expect(() => new window.FormData(window.document.body)).toThrow(TypeError);
    expect(() => new window.FormData(element, element)).toThrow(TypeError);
    expect(() => window.FormData()).toThrow("use new");
  });

  it("must be a class", () => {
    expect(() => createDomEnvironment({ window: {}, FormData: 1 as never })).toThrow("must be a class");
  });
});
