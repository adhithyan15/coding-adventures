// element.test.ts — MosaicHostElement + defineMosaicElement.
//
// Without a DOM the base class is a plain class, so a test element supplies
// shadowRoot / attachShadow itself and the test calls the lifecycle hooks the
// way a browser would on insertion and removal. The registry is injected.

import { describe, it, expect, fn, beforeEach } from "@coding-adventures/test-bootstrap";
import { MosaicStore } from "../src/store.js";
import type { MosaicAction } from "../src/action.js";
import {
  MosaicHostElement,
  defineMosaicElement,
  type ElementRegistry,
} from "../src/element.js";
import { bindText } from "../src/dom.js";
import { fakeElement, type FakeElement } from "./fake-dom.ts";

interface S {
  text: string;
  count: number;
}

class SetText implements MosaicAction<S> {
  constructor(public readonly text: string) {}
  apply(s: S): S {
    return { ...s, text: this.text };
  }
}

class Increment implements MosaicAction<S> {
  apply(s: S): S {
    return { ...s, count: s.count + 1 };
  }
}

const initial: S = { text: "hello", count: 0 };

/** The DOM members the base class reads, provided by the test. */
abstract class FakeHost<State> extends MosaicHostElement<State> {
  root: FakeElement | null = null;
  get shadowRoot(): ShadowRoot | null {
    return this.root as unknown as ShadowRoot | null;
  }
  attachShadow(_init: ShadowRootInit): ShadowRoot {
    if (this.root !== null) throw new Error("shadow root already attached");
    this.root = fakeElement();
    return this.root as unknown as ShadowRoot;
  }
}

/** A registry that refuses redefinition, as customElements does. */
const fakeRegistry = () => {
  const defined = new Map<string, CustomElementConstructor>();
  const define = fn(
    (tag: string, ctor: CustomElementConstructor, _options?: ElementDefinitionOptions) => {
      if (defined.has(tag)) throw new Error("already defined");
      defined.set(tag, ctor);
    },
  );
  const registry: ElementRegistry = {
    get: (tag) => defined.get(tag),
    define: define as unknown as ElementRegistry["define"],
  };
  return { registry, define };
};

/**
 * Test subclass: renders a single text span bound to state.text in
 * its shadow root, plus exposes a publicDispatch wrapper so tests
 * can call dispatch from outside.
 */
class TextElement extends FakeHost<S> {
  span: HTMLSpanElement;
  bindStoreCallCount = 0;

  constructor() {
    super();
    const shadow = this.attachShadowIfNeeded();
    this.span = fakeElement();
    shadow.appendChild(this.span);
  }

  protected bindStore(store: MosaicStore<S>): void {
    this.bindStoreCallCount++;
    this.track(bindText(this.span, store, (s) => s.text));
  }

  publicDispatch(action: MosaicAction<S>): void {
    this.dispatch(action);
  }
}

let tagCounter = 0;
const uniqueTag = (): string => `mosaic-test-${++tagCounter}`;

describe("MosaicHostElement", () => {
  let store: MosaicStore<S>;

  beforeEach(() => {
    store = new MosaicStore<S>({ initialState: { ...initial } });
  });

  it("does not bind before connection", () => {
    const el = new TextElement();
    el.store = store;
    // Not connected yet
    expect(el.bindStoreCallCount).toBe(0);
  });

  it("invokes bindStore on connection when store is set", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(1);
    expect(el.span.textContent).toBe("hello");
  });

  it("does not invoke bindStore on connection without a store", () => {
    const el = new TextElement();
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(0);
    el.disconnectedCallback();
  });

  it("invokes bindStore when store is set AFTER connection", () => {
    const el = new TextElement();
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(0);
    el.store = store;
    expect(el.bindStoreCallCount).toBe(1);
  });

  it("rebinds when store is reassigned while connected", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(1);
    const store2 = new MosaicStore<S>({ initialState: { text: "two", count: 0 } });
    el.store = store2;
    expect(el.bindStoreCallCount).toBe(2);
    expect(el.span.textContent).toBe("two");
  });

  it("disposes bindings on disconnect", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    store.dispatch(new SetText("world"));
    expect(el.span.textContent).toBe("world");
    el.disconnectedCallback();
    // After disconnect, further dispatches should NOT update the
    // element's text content (the binding has been disposed).
    store.dispatch(new SetText("ignored"));
    expect(el.span.textContent).toBe("world");
  });

  it("reconnect after disconnect rebinds (no stale bindings)", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(1);
    el.disconnectedCallback();
    el.connectedCallback();
    expect(el.bindStoreCallCount).toBe(2);
    store.dispatch(new SetText("after-reconnect"));
    expect(el.span.textContent).toBe("after-reconnect");
  });

  it("attachShadowIfNeeded is idempotent", () => {
    const el = new TextElement();
    const shadow1 = el.attachShadowIfNeeded();
    const shadow2 = el.attachShadowIfNeeded();
    expect(shadow1).toBe(shadow2);
  });

  it("attachShadowIfNeeded respects pre-existing shadow root", () => {
    // Define a separate test class that DOESN'T attach a shadow in
    // its constructor, to exercise the "subclass attached one
    // independently" branch.
    class BareElement extends FakeHost<S> {
      protected bindStore(_store: MosaicStore<S>): void {
        // no-op
      }
    }
    const el = new BareElement();
    const preAttached = el.attachShadow({ mode: "open" });
    const fromHelper = el.attachShadowIfNeeded();
    expect(fromHelper).toBe(preAttached);
  });

  it("dispatch shortcut delegates to the store", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    el.publicDispatch(new SetText("from-dispatch"));
    expect(store.state.text).toBe("from-dispatch");
    expect(el.span.textContent).toBe("from-dispatch");
  });

  it("dispatch throws when no store is bound", () => {
    const el = new TextElement();
    expect(() => el.publicDispatch(new Increment())).toThrow(/cannot dispatch/);
  });

  it("setting store to the same reference is a no-op", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    const before = el.bindStoreCallCount;
    el.store = store;
    expect(el.bindStoreCallCount).toBe(before);
  });

  it("setting store to null disposes existing bindings while connected", () => {
    const el = new TextElement();
    el.store = store;
    el.connectedCallback();
    store.dispatch(new SetText("present"));
    expect(el.span.textContent).toBe("present");
    el.store = null;
    store.dispatch(new SetText("after-null"));
    expect(el.span.textContent).toBe("present");
  });

  it("a bad unsubscribe doesn't prevent other unsubscribes from running", () => {
    class BadUnsubElement extends FakeHost<S> {
      otherUnsubRan = false;
      protected bindStore(_s: MosaicStore<S>): void {
        this.track(() => {
          throw new Error("first one throws");
        });
        this.track(() => {
          this.otherUnsubRan = true;
        });
      }
    }
    const el = new BadUnsubElement();
    el.store = store;
    el.connectedCallback();
    el.disconnectedCallback(); // triggers cleanup
    expect(el.otherUnsubRan).toBe(true);
  });

  it("store getter returns null before any store is assigned", () => {
    const el = new TextElement();
    expect(el.store).toBe(null);
  });

  it("store getter returns the assigned store", () => {
    const el = new TextElement();
    el.store = store;
    expect(el.store).toBe(store);
  });
});

describe("defineMosaicElement", () => {
  class E1 extends MosaicHostElement<S> {
    protected bindStore(_s: MosaicStore<S>): void {}
  }
  class E2 extends MosaicHostElement<S> {
    protected bindStore(_s: MosaicStore<S>): void {}
  }

  it("registers a class with the registry", () => {
    const { registry } = fakeRegistry();
    const tag = uniqueTag();
    defineMosaicElement(tag, E1, undefined, registry);
    expect(registry.get(tag)).toBe(E1);
  });

  it("is idempotent — second call with same tag is a no-op", () => {
    const { registry, define } = fakeRegistry();
    const tag = uniqueTag();
    defineMosaicElement(tag, E1, undefined, registry);
    defineMosaicElement(tag, E2, undefined, registry); // should not throw
    // First definition wins
    expect(registry.get(tag)).toBe(E1);
    expect(define).toHaveBeenCalledTimes(1);
  });

  it("throws when there is no customElements registry", () => {
    // This process has no customElements, so the default is undefined.
    expect(() => defineMosaicElement(uniqueTag(), E1)).toThrow(
      /customElements is not available/,
    );
  });

  it("accepts ElementDefinitionOptions third argument", () => {
    const { registry, define } = fakeRegistry();
    const tag = uniqueTag();
    defineMosaicElement(tag, E1, {}, registry);
    expect(define).toHaveBeenCalledWith(tag, E1, {});
  });
});
