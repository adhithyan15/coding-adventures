/** Dispatch, listeners, `on…` handlers and the event classes (BR05 §5.1–5.3). */
import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment } from "../src/index.js";
import type { Event } from "../src/index.js";
import { env, metered, nest, reporting } from "./support.js";

describe("dispatch order", () => {
  it("goes down in capture, then up in bubble, ending at the window", () => {
    const made = reporting();
    const { div, p, button } = nest(made);
    const { document } = made;
    const seen: string[] = [];
    const places = { window: null, document, html: document.documentElement, body: document.body, div, p, button };
    for (const [name, node] of Object.entries(places)) {
      for (const capture of [false, true]) {
        const listen = (event: Event): void => {
          seen.push(`${name}:${capture ? "c" : "b"}:${event.eventPhase}`);
          expect(event.currentTarget).toBe(node ?? made.window);
          expect(event.target).toBe(button);
        };
        if (node === null) made.addEventListener("go", listen, capture);
        else node.addEventListener("go", listen, capture);
      }
    }
    const event = new made.Event("go", { bubbles: true });
    expect(button.dispatchEvent(event)).toBe(true);
    expect(seen.join(" ")).toBe(
      "window:c:1 document:c:1 html:c:1 body:c:1 div:c:1 p:c:1 button:c:2 " +
        "button:b:2 p:b:3 div:b:3 body:b:3 html:b:3 document:b:3 window:b:3",
    );
    expect([event.target, event.currentTarget, event.eventPhase, event.composedPath()]).toEqual([button, null, 0, []]);

    seen.length = 0;
    button.dispatchEvent(new made.Event("go"));
    expect(seen.join(" ")).toBe("window:c:1 document:c:1 html:c:1 body:c:1 div:c:1 p:c:1 button:c:2 button:b:2");
  });

  it("reports the path, which ends at the window only when connected", () => {
    const made = reporting();
    const { div, p, button } = nest(made);
    let path: object[] = [];
    button.addEventListener("go", (event: Event) => (path = event.composedPath()));
    button.dispatchEvent(new made.Event("go"));
    expect(path.length).toBe(7);
    expect(path[0]).toBe(button);
    expect(path[6]).toBe(made.window);
    made.document.body!.removeChild(div);
    button.dispatchEvent(new made.Event("go"));
    expect(path).toEqual([button, p, div]);
    // `load` does not travel past the document.
    made.document.body!.appendChild(div);
    button.addEventListener("load", (event: Event) => (path = event.composedPath()));
    button.dispatchEvent(new made.Event("load"));
    expect(path.length).toBe(6);
  });

  it("serves the window as a target of its own", () => {
    const made = reporting();
    const seen: unknown[] = [];
    function listen(this: unknown, event: Event): void {
      seen.push(this, event.target, event.composedPath().length);
    }
    made.addEventListener("resize", listen);
    made.dispatchEvent(new made.Event("resize"));
    made.removeEventListener("resize", listen);
    made.dispatchEvent(new made.Event("resize"));
    expect(seen.length).toBe(3);
    expect(seen[0]).toBe(made.window);
    expect(seen[1]).toBe(made.window);
    expect(seen[2]).toBe(1);
  });

  it("stopPropagation finishes the node, stopImmediatePropagation does not", () => {
    for (const [how, expected] of [
      ["stopPropagation", "a b"],
      ["stopImmediatePropagation", "a"],
      ["cancelBubble", "a b"],
    ] as const) {
      const made = reporting();
      const { p, button } = nest(made);
      const seen: string[] = [];
      button.addEventListener("go", (event: Event) => {
        seen.push("a");
        if (how === "cancelBubble") event.cancelBubble = true;
        else event[how]();
        expect(event.cancelBubble).toBe(true);
      });
      button.addEventListener("go", () => seen.push("b"));
      p.addEventListener("go", () => seen.push("parent"));
      const event = new made.Event("go", { bubbles: true });
      button.dispatchEvent(event);
      expect([seen.join(" "), event.cancelBubble]).toEqual([expected, false]);
    }
  });

  it("stops at the target's capture pass, and before the first node if already stopped", () => {
    const made = reporting();
    const { div, button } = nest(made);
    const seen: string[] = [];
    button.addEventListener("go", (event: Event) => event.stopPropagation(), true);
    button.addEventListener("go", () => seen.push("bubble at target"));
    button.dispatchEvent(new made.Event("go"));
    div.addEventListener("go", () => seen.push("div"), true);
    const event = new made.Event("go");
    event.stopPropagation();
    event.cancelBubble = false;
    button.dispatchEvent(event);
    expect(seen).toEqual([]);
  });

  it("property: the order is capture down, then bubble up, up to the first stop", () => {
    const listener = Gen.list(3, 3, Gen.u8());
    assertProperty(
      Gen.list(0, 14, listener),
      (specs) => {
        const made = reporting();
        const { div, p, button } = nest(made);
        const chain = [button, p, div, made.document.body!];
        const seen: number[] = [];
        const added = specs.map(([node, capture, stop], id) => {
          const entry = { id, level: Number(node) % 4, capture: Number(capture) % 2 === 0, stop: Number(stop) % 8 === 0 };
          chain[entry.level].addEventListener(
            "go",
            (event: Event) => {
              seen.push(id);
              if (entry.stop) event.stopPropagation();
            },
            entry.capture,
          );
          return entry;
        });
        const bubbles = specs.length % 2 === 0;
        button.dispatchEvent(new made.Event("go", { bubbles }));
        // The model: one visit per node and pass, a stop ends after that visit.
        const visits = [3, 2, 1, 0].map((level) => ({ level, capture: true }));
        for (const level of bubbles ? [0, 1, 2, 3] : [0]) visits.push({ level, capture: false });
        const expected: number[] = [];
        for (const visit of visits) {
          const here = added.filter((entry) => entry.level === visit.level && entry.capture === visit.capture);
          expected.push(...here.map((entry) => entry.id));
          if (here.some((entry) => entry.stop)) break;
        }
        return expected.join() === seen.join();
      },
      { numTests: 300, seed: 0x52n },
    );
  });
});

describe("listener registration", () => {
  it("registers a callback once per capture, and removes by both", () => {
    const made = reporting();
    const { button } = nest(made);
    let calls = 0;
    const listen = (): void => void calls++;
    const fire = (): number => {
      calls = 0;
      button.dispatchEvent(new made.Event("go"));
      return calls;
    };
    button.addEventListener("go", listen);
    button.addEventListener("go", listen, { capture: false, once: true });
    button.addEventListener("go", listen, true);
    expect(fire()).toBe(2);
    button.removeEventListener("go", listen, { capture: true });
    button.removeEventListener("go", () => {});
    button.removeEventListener("never", listen);
    expect(fire()).toBe(1);
    button.removeEventListener("go", listen);
    expect(fire()).toBe(0);
  });

  it("removes a `once` listener before calling it", () => {
    const made = reporting();
    const { button } = nest(made);
    let calls = 0;
    button.addEventListener(
      "go",
      () => {
        calls++;
        button.dispatchEvent(new made.Event("go"));
      },
      { once: true },
    );
    button.dispatchEvent(new made.Event("go"));
    expect([calls, made.errors.length]).toEqual([1, 0]);
  });

  it("calls `handleEvent` on the object, and ignores a null listener", () => {
    const made = reporting();
    const { button } = nest(made);
    const object = {
      calls: 0,
      handleEvent(): void {
        this.calls++;
      },
    };
    button.addEventListener("go", object);
    button.addEventListener("go", null);
    button.addEventListener("go", undefined as unknown as null);
    button.addEventListener("go", {} as never);
    button.dispatchEvent(new made.Event("go"));
    expect([object.calls, made.errors.length]).toEqual([1, 1]);
    button.removeEventListener("go", object);
  });

  it("does not run a listener added to the current node, nor one already removed", () => {
    const made = reporting();
    const { p, button } = nest(made);
    const seen: string[] = [];
    const late = (): void => void seen.push("late");
    const gone = (): void => void seen.push("gone");
    button.addEventListener("go", () => {
      button.addEventListener("go", late);
      button.removeEventListener("go", gone);
      // A node the event has not reached yet takes new listeners, as in the DOM standard.
      p.addEventListener("go", () => seen.push("parent"), { once: true });
    });
    button.addEventListener("go", gone);
    button.dispatchEvent(new made.Event("go", { bubbles: true }));
    expect(seen).toEqual(["parent"]);
    button.dispatchEvent(new made.Event("go", { bubbles: true }));
    expect(seen).toEqual(["parent", "late", "parent"]);
  });

  it("honours an abort signal, before and after registration", () => {
    const made = reporting();
    const { button } = nest(made);
    let calls = 0;
    const listen = (): void => void calls++;
    const fire = (): number => {
      calls = 0;
      button.dispatchEvent(new made.Event("go"));
      return calls;
    };
    button.addEventListener("go", listen, { signal: { aborted: true } });
    expect(fire()).toBe(0);
    const controller = new AbortController();
    button.addEventListener("go", listen, { signal: controller.signal });
    expect(fire()).toBe(1);
    controller.abort();
    expect(fire()).toBe(0);
    // An aborted entry that no dispatch has swept does not block a new one.
    const signal = { aborted: false };
    button.addEventListener("go", listen, { signal });
    signal.aborted = true;
    button.addEventListener("go", listen);
    expect(fire()).toBe(1);
    for (const bad of [null, 1, {}, { aborted: "no" }]) {
      expect(() => button.addEventListener("go", listen, { signal: bad as never })).toThrow(TypeError);
    }
  });

  it("reads a new signal once, and lets nothing change while it is read (CWE-367)", () => {
    const made = env();
    const body = made.document.body!;
    const kept = (): void => {};
    body.addEventListener("go", kept);
    let reads = 0;
    let meddle: (() => void) | null = null;
    const signal = {
      get aborted(): boolean {
        reads++;
        meddle?.();
        return false;
      },
    };
    body.addEventListener("go", () => {}, { signal });
    expect(reads).toBe(1);
    // A second listener on the same signal reads it once more, not twice.
    body.addEventListener("go", () => {}, { signal });
    expect(reads).toBe(2);
    for (const change of [
      () => body.removeEventListener("go", kept),
      () => body.addEventListener("go", () => {}),
      () => body.dispatchEvent(new made.Event("go")),
      () => made.document.body!.appendChild(made.document.createElement("i")),
    ]) {
      meddle = change;
      expect(() => body.addEventListener("other", () => {}, { signal })).toThrow("dom-env refuses a change");
      // The same while a dispatch reads it.
      expect(() => body.dispatchEvent(new made.Event("go"))).toThrow("dom-env refuses a change");
    }
    expect(body.childNodes.length).toBe(0);
  });

  it("ignores preventDefault in a passive listener and on a fixed event", () => {
    const made = reporting();
    const { button } = nest(made);
    let inside: boolean[] = [];
    button.addEventListener(
      "go",
      (event: Event) => {
        event.preventDefault();
        event.returnValue = false;
        inside = [event.defaultPrevented, event.returnValue];
      },
      { passive: true },
    );
    expect(button.dispatchEvent(new made.Event("go", { cancelable: true }))).toBe(true);
    expect(inside).toEqual([false, true]);
    const fixed = new made.Event("x");
    fixed.preventDefault();
    expect(fixed.defaultPrevented).toBe(false);
    const open = new made.Event("x", { cancelable: true });
    open.returnValue = true;
    expect(open.returnValue).toBe(true);
    open.returnValue = false;
    expect([open.defaultPrevented, button.dispatchEvent(open)]).toEqual([true, false]);
  });

  it("answers React's probe for passive support", () => {
    const made = env();
    let read = 0;
    const options = Object.defineProperty({}, "passive", { get: () => ++read });
    made.addEventListener("test", null, options);
    made.removeEventListener("test", null, options);
    expect(read).toBe(2);
  });
});

describe("on… handler properties", () => {
  it("runs in the place it was first set, and `return false` cancels", () => {
    const made = reporting();
    const { button } = nest(made);
    const seen: string[] = [];
    button.addEventListener("click", () => seen.push("first"));
    button.onclick = () => seen.push("replaced");
    button.addEventListener("click", () => seen.push("last"));
    const handler = function (this: unknown): boolean {
      expect(this).toBe(button);
      seen.push("handler");
      return false;
    };
    button.onclick = handler;
    expect(button.onclick).toBe(handler);
    expect(button.dispatchEvent(new made.MouseEvent("click", { cancelable: true }))).toBe(false);
    expect(seen.join(" ")).toBe("first handler last");
    // The handler is not a listener that `removeEventListener` can take away.
    button.removeEventListener("click", handler);
    expect(button.onclick).toBe(handler);
    button.onclick = null;
    button.onclick = null;
    seen.length = 0;
    button.dispatchEvent(new made.MouseEvent("click"));
    expect(seen.join(" ")).toBe("first last");
  });

  it("is on HTML and SVG elements and the document", () => {
    const made = reporting();
    const svg = made.document.createElementNS("http://www.w3.org/2000/svg", "svg") as InstanceType<typeof made.SVGElement>;
    let calls = 0;
    svg.onkeydown = () => calls++;
    made.document.onkeydown = () => calls++;
    made.document.body!.appendChild(svg);
    svg.dispatchEvent(new made.KeyboardEvent("keydown", { bubbles: true }));
    expect(calls).toBe(2);
    expect("oninput" in made.document).toBe(true);
    const object = { handleEvent: () => calls++ };
    svg.onclick = object as never;
    svg.dispatchEvent(new made.Event("click"));
    expect(calls).toBe(3);
  });
});

describe("event classes (BR05 §5.3)", () => {
  it("read their init dictionaries, with browser defaults", () => {
    const made = env();
    const target = made.document.body!;
    const mouse = new made.MouseEvent("mousemove", {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: target,
      detail: 2,
      screenX: 1,
      screenY: 2,
      clientX: 3,
      clientY: 4,
      movementX: 5,
      movementY: 6,
      button: 1,
      buttons: 2,
      ctrlKey: true,
      metaKey: true,
      relatedTarget: target,
    });
    expect([mouse.type, mouse.bubbles, mouse.cancelable, mouse.composed, mouse.detail]).toEqual([
      "mousemove",
      true,
      true,
      true,
      2,
    ]);
    expect([mouse.screenX, mouse.screenY, mouse.clientX, mouse.clientY, mouse.pageX, mouse.pageY]).toEqual([
      1, 2, 3, 4, 3, 4,
    ]);
    expect([mouse.movementX, mouse.movementY, mouse.button, mouse.buttons]).toEqual([5, 6, 1, 2]);
    expect([mouse.ctrlKey, mouse.shiftKey, mouse.altKey, mouse.metaKey]).toEqual([true, false, false, true]);
    expect([mouse.getModifierState("Control"), mouse.getModifierState("Shift"), mouse.getModifierState("toString")])
      .toEqual([true, false, false]);
    expect(mouse.view).toBe(target);
    expect(mouse.relatedTarget).toBe(target);

    const key = new made.KeyboardEvent("keydown", {
      key: "Enter",
      code: "Enter",
      location: 1,
      repeat: true,
      isComposing: true,
      charCode: 2,
      keyCode: 13,
      which: 13,
      shiftKey: true,
      altKey: true,
    });
    expect([key.key, key.code, key.location, key.repeat, key.isComposing, key.charCode, key.keyCode, key.which]).toEqual([
      "Enter", "Enter", 1, true, true, 2, 13, 13,
    ]);
    expect([key.ctrlKey, key.shiftKey, key.altKey, key.metaKey, key.getModifierState("Alt")]).toEqual([
      false, true, true, false, true,
    ]);

    let reads = 0;
    const once = Object.defineProperty({}, "data", { enumerable: true, get: () => (++reads === 1 ? "d" : null) });
    expect([new made.InputEvent("input", once).data, reads]).toEqual(["d", 1]);
    const input = new made.InputEvent("input", { data: "a", inputType: "insertText", isComposing: true });
    expect([input.data, input.inputType, input.isComposing]).toEqual(["a", "insertText", true]);
    expect([new made.InputEvent("input").data, new made.InputEvent("input", { data: null }).data]).toEqual([null, null]);
    expect(new made.FocusEvent("focus", { relatedTarget: target }).relatedTarget).toBe(target);
    expect(new made.FocusEvent("focus").relatedTarget).toBeNull();
    expect(new made.SubmitEvent("submit", { submitter: target }).submitter).toBe(target);
    const detail = { deep: { value: 1 } };
    expect(new made.CustomEvent("x", { detail }).detail).toBe(detail);
    expect(new made.CustomEvent("x").detail).toBeNull();
    const plain = new made.UIEvent("x", null as never);
    expect([plain.view, plain.detail, plain.bubbles, plain.isTrusted, plain.timeStamp]).toEqual([
      null, 0, false, false, 0,
    ]);
    expect([made.Event.NONE, made.Event.CAPTURING_PHASE, made.Event.AT_TARGET, made.Event.BUBBLING_PHASE]).toEqual([
      0, 1, 2, 3,
    ]);
    expect((plain as unknown as { BUBBLING_PHASE: number }).BUBBLING_PHASE).toBe(3);
    expect(mouse instanceof made.UIEvent && mouse instanceof made.Event).toBe(true);
  });

  it("refuses a missing type, a primitive init, a bad number and a primitive target", () => {
    const made = env();
    const classes = [made.Event, made.CustomEvent, made.UIEvent, made.MouseEvent, made.KeyboardEvent, made.FocusEvent];
    for (const Class of [...classes, made.InputEvent, made.SubmitEvent]) {
      expect(() => Reflect.construct(Class, [])).toThrow(TypeError);
      expect(() => new Class("x", 1 as never)).toThrow(TypeError);
    }
    for (const bad of [NaN, Infinity, "x"]) {
      expect(() => new made.MouseEvent("x", { clientX: bad as number })).toThrow(TypeError);
    }
    expect(() => new made.FocusEvent("x", { relatedTarget: 1 as never })).toThrow(TypeError);
  });

  it("numbers each first dispatch instead of reading a clock", () => {
    const made = env();
    const first = new made.Event("a");
    const second = new made.Event("a");
    made.document.dispatchEvent(first);
    made.document.dispatchEvent(second);
    made.document.dispatchEvent(first);
    expect([first.timeStamp, second.timeStamp]).toEqual([1, 2]);
  });
});

describe("counted work (the injected meter)", () => {
  it("is linear in the path and the listeners", () => {
    for (const [depth, listeners] of [
      [10, 10],
      [100, 500],
    ]) {
      const made = metered();
      let node = made.document.body!;
      for (let i = 0; i < depth; i++) node = node.appendChild(made.document.createElement("div"));
      for (let i = 0; i < listeners; i++) node.addEventListener("go", () => {});
      const before = made.meter.total;
      node.dispatchEvent(new made.Event("go", { bubbles: true }));
      // The path (target, depth - 1 divs, body, html, document, window), the
      // target's list once per pass, and one per listener called.
      expect(made.meter.total - before).toBe(depth + 4 + 2 * listeners + listeners);
    }
  });

  it("stops a runaway chain of dispatches, and leaves the event usable", () => {
    const made = metered();
    const body = made.document.body!;
    body.addEventListener("go", () => {});
    const event = new made.Event("go");
    made.meter.fuel = made.meter.total + 6; // the path, the lists, then out
    expect(() => body.dispatchEvent(event)).toThrow("out of fuel");
    made.meter.fuel = Infinity;
    expect([event.eventPhase, event.currentTarget, event.composedPath()]).toEqual([0, null, []]);
    expect(body.dispatchEvent(event)).toBe(true);
  });

  it("calls reportError with no `this` (LOW-3)", () => {
    const seen: unknown[] = [];
    const made = createDomEnvironment({
      window: {},
      reportError: function (this: unknown, error: unknown): void {
        seen.push(this, (error as Error).message);
      },
    });
    made.document.addEventListener("go", () => {
      throw new Error("boom");
    });
    made.document.dispatchEvent(new made.Event("go"));
    expect(seen).toEqual([undefined, "boom"]);
  });

  it("delivers everything when reportError throws, then throws its first error", () => {
    let reports = 0;
    const made = createDomEnvironment({
      window: {},
      reportError: () => {
        throw new Error(`report ${++reports}`);
      },
    });
    const { document } = made;
    const box = document.body!.appendChild(document.createElement("input")) as InstanceType<typeof made.HTMLInputElement>;
    box.setAttribute("type", "checkbox");
    const seen: string[] = [];
    const broken = (): void => {
      throw new Error("listener");
    };
    for (const type of ["click", "input", "change", "focus"]) {
      box.addEventListener(type, broken);
      box.addEventListener(type, () => seen.push(type));
    }
    expect(() => box.dispatchEvent(new made.MouseEvent("click"))).toThrow("report 1");
    expect([seen.join(), box.checked, reports]).toEqual(["click,input,change", true, 3]);
    // Focus finishes too, and the next task starts clean.
    expect(() => box.focus()).toThrow("report 4");
    expect([seen.at(-1), document.activeElement === box]).toEqual(["focus", true]);
    expect(document.dispatchEvent(new made.Event("quiet"))).toBe(true);
  });

  it("must be given a function to report to", () => {
    expect(() => createDomEnvironment({ window: {}, reportError: 1 as never })).toThrow(TypeError);
  });
});
