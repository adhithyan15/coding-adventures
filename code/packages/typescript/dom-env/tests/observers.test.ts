/**
 * `MutationObserver` (BR05 §9, slice 7), with the scheduler a fake the test
 * steps: nothing is delivered until a test says so.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createDomEnvironment, DomBudgetError, DomError, DomRefusedError, SVG_NAMESPACE } from "../src/index.js";
import type { DomEnvBudget, DomEnvScheduler, DomEnvMeter } from "../src/index.js";
import { FakeScheduler } from "./fake-scheduler.js";
import { env, thrownBy } from "./support.js";

function watched(budget: Partial<DomEnvBudget> = {}, meter?: DomEnvMeter): any {
  const scheduler = new FakeScheduler();
  const errors: unknown[] = [];
  const window = createDomEnvironment({
    window: {},
    budget,
    scheduler,
    meter,
    reportError: (error) => errors.push(error),
  });
  return { window, scheduler, errors, document: window.document, body: window.document.body };
}

/** A record, written as a line. */
const name = (node: any): string => (node === null ? "-" : node.nodeType === 1 ? node.localName : node.data);
function line(record: any): string {
  const nodes = (list: any): string => [...list].map(name).join();
  if (record.type === "childList") {
    return `${name(record.target)} +[${nodes(record.addedNodes)}] -[${nodes(record.removedNodes)}] ${name(record.previousSibling)}<>${name(record.nextSibling)}`;
  }
  return `${record.type} ${name(record.target)} ${record.attributeName} was ${record.oldValue}`;
}

/** Observe `target` and collect lines. */
function observe(window: any, target: any, options: object): { observer: any; lines: string[]; calls: number[] } {
  const lines: string[] = [];
  const calls: number[] = [];
  const observer = new window.MutationObserver(function (this: unknown, records: any[], self: unknown) {
    expect(self).toBe(observer);
    expect(this).toBe(observer);
    calls.push(records.length);
    lines.push(...records.map(line));
  });
  observer.observe(target, options);
  return { observer, lines, calls };
}

const ALL = { childList: true, attributes: true, characterData: true, subtree: true };

describe("MutationObserver: what is recorded", () => {
  it("tells of changes at the next microtask, not before", () => {
    const { window, scheduler, body, document } = watched();
    const seen = observe(window, body, ALL);
    const div = body.appendChild(document.createElement("div"));
    div.setAttribute("title", "t");
    expect([seen.calls, scheduler.microtasks.length]).toEqual([[], 1]);
    scheduler.run();
    expect(seen.calls).toEqual([2]);
    expect(seen.lines).toEqual(["body +[div] -[] -<>-", "attributes div title was null"]);
    scheduler.run();
    expect(seen.calls).toEqual([2]);
  });

  it("records each kind of tree change with its neighbours", () => {
    const { window, scheduler, body, document } = watched();
    const make = (tag: string): any => document.createElement(tag);
    const [a, b, c] = ["a", "b", "i"].map((tag) => body.appendChild(make(tag)));
    const elsewhere = body.appendChild(make("p"));
    const seen = observe(window, body, { childList: true, subtree: true });
    const take = (): string[] => seen.observer.takeRecords().map(line);
    body.insertBefore(c, a);
    expect(take()).toEqual(["body +[] -[i] b<>p", "body +[i] -[] -<>a"]);
    elsewhere.appendChild(b);
    expect(take()).toEqual(["body +[] -[b] a<>p", "p +[b] -[] -<>-"]);
    body.removeChild(a);
    expect(take()).toEqual(["body +[] -[a] i<>p"]);
    elsewhere.textContent = "x";
    expect(take()).toEqual(["p +[x] -[b] -<>-"]);
    elsewhere.textContent = "";
    elsewhere.textContent = "";
    expect(take()).toEqual(["p +[] -[x] -<>-"]);
    elsewhere.innerHTML = "<em></em><em></em>";
    expect(take()).toEqual(["p +[em,em] -[] -<>-"]);
    elsewhere.innerHTML = "<select><option></option></select>";
    expect(take()).toEqual(["p +[select] -[em,em] -<>-"]);
    scheduler.run();
    expect(seen.calls).toEqual([]); // all taken
  });

  it("records attributes and text, with old values only if asked", () => {
    const { window, body, document } = watched();
    const div = body.appendChild(document.createElement("div"));
    const text = div.appendChild(document.createTextNode("one"));
    const plain = observe(window, body, ALL);
    const asking = observe(window, body, { subtree: true, attributeOldValue: true, characterDataOldValue: true });
    div.className = "x";
    div.classList.add("y");
    div.style.color = "red";
    div.removeAttribute("class");
    div.removeAttribute("class");
    text.data = "two";
    text.nodeValue = "three";
    text.textContent = "four";
    expect(asking.observer.takeRecords().map(line)).toEqual([
      "attributes div class was null",
      "attributes div class was x",
      "attributes div style was null",
      "attributes div class was x y",
      "characterData four null was one",
      "characterData four null was two",
      "characterData four null was three",
    ]);
    expect(plain.observer.takeRecords().every((record: any) => record.oldValue === null)).toBe(true);
  });

  it("watches only what was asked for, where it was asked for", () => {
    const { window, body, document } = watched();
    const div = body.appendChild(document.createElement("div"));
    const inner = div.appendChild(document.createElement("p"));
    const near = observe(window, div, { childList: true, attributes: true });
    const filtered = observe(window, body, { subtree: true, attributeFilter: ["title"] });
    inner.setAttribute("title", "1");
    inner.setAttribute("lang", "en");
    inner.appendChild(document.createElement("b"));
    div.setAttribute("lang", "fr");
    expect(near.observer.takeRecords().map(line)).toEqual(["attributes div lang was null"]);
    expect(filtered.observer.takeRecords().map(line)).toEqual(["attributes p title was null"]);
  });

  it("gives one observer one record for a change, however many of its targets see it", () => {
    const { window, body, document } = watched();
    const div = body.appendChild(document.createElement("div"));
    const seen = observe(window, body, { subtree: true, attributes: true });
    seen.observer.observe(div, { attributes: true, attributeOldValue: true });
    div.setAttribute("lang", "a");
    div.setAttribute("lang", "b");
    expect(seen.observer.takeRecords().map(line)).toEqual([
      "attributes div lang was null",
      "attributes div lang was a",
    ]);
  });

  it("replaces the options on observing a target again, and stops on disconnect", () => {
    const { window, scheduler, body, document } = watched();
    const seen = observe(window, body, { childList: true });
    seen.observer.observe(body, { attributes: true });
    body.appendChild(document.createElement("div"));
    body.lang = "x";
    body.setAttribute("lang", "en");
    expect(seen.observer.takeRecords().length).toBe(1);
    body.setAttribute("lang", "de");
    seen.observer.disconnect();
    body.setAttribute("lang", "fr");
    scheduler.run();
    expect([seen.calls, seen.observer.takeRecords()]).toEqual([[], []]);
    seen.observer.observe(body, { attributes: true });
    body.setAttribute("lang", "nl");
    scheduler.run();
    expect(seen.calls).toEqual([1]);
  });

  it("keeps the other observers of a node when one disconnects", () => {
    const { window, body } = watched();
    const first = observe(window, body, ALL);
    const second = observe(window, body, ALL);
    first.observer.disconnect();
    first.observer.disconnect();
    body.setAttribute("lang", "x");
    expect([first.observer.takeRecords().length, second.observer.takeRecords().length]).toEqual([0, 1]);
  });

  it("gives records that cannot be changed, with static lists", () => {
    const { window, body, document } = watched();
    const seen = observe(window, body, { childList: true });
    const div = body.appendChild(document.createElement("div"));
    const [record] = seen.observer.takeRecords();
    body.removeChild(div);
    expect([Object.isFrozen(record), record.addedNodes.length, record.addedNodes[0], record.addedNodes.item(0)]).toEqual([true, 1, div, div]);
    expect(record.attributeNamespace).toBe(null);
  });

  it("observes a document, a text and an SVG element", () => {
    const { window, document, body } = watched();
    const svg = body.appendChild(document.createElementNS(SVG_NAMESPACE, "svg"));
    const text = body.appendChild(document.createTextNode("a"));
    const all = observe(window, document, ALL);
    const only = observe(window, text, { characterData: true });
    svg.setAttribute("viewBox", "0 0 1 1");
    text.data = "b";
    expect([all.observer.takeRecords().length, only.observer.takeRecords().length]).toEqual([2, 1]);
  });

  it("serves a waitFor-like loop: changes made by a callback arrive at the next turn", () => {
    const { window, scheduler, body, document } = watched();
    const turns: number[] = [];
    const observer = new window.MutationObserver((records: any[]) => {
      turns.push(records.length);
      if (turns.length < 3) body.appendChild(document.createElement("i"));
    });
    observer.observe(body, { childList: true });
    body.appendChild(document.createElement("i"));
    while (scheduler.run() > 0);
    expect(turns).toEqual([1, 1, 1]);
  });
});

describe("MutationObserver: CWE-20, what it refuses", () => {
  it("refuses a callback, a target or options that are not what they must be", () => {
    const { window, body } = watched();
    expect(() => new window.MutationObserver(1)).toThrow(TypeError);
    const observer = new window.MutationObserver(() => {});
    expect(observer.takeRecords()).toEqual([]);
    observer.disconnect();
    for (const target of [null, undefined, {}, window, 3]) {
      expect(() => observer.observe(target, { childList: true })).toThrow(TypeError);
    }
    const bad: unknown[] = [
      undefined,
      null,
      "childList",
      {},
      { subtree: true },
      Object.create({ childList: true }),
      { attributeOldValue: true, attributes: false, childList: true },
      { attributeFilter: ["a"], attributes: false, childList: true },
      { characterDataOldValue: true, characterData: false, childList: true },
      { attributeFilter: "class" },
    ];
    for (const options of bad) expect(() => observer.observe(body, options)).toThrow(TypeError);
    expect(() => observer.observe(body, { attributeFilter: new Array(257).fill("a") })).toThrow("maxAttributesPerElement");
    expect(() => observer.observe(body, { attributeFilter: ["a".repeat(257)] })).toThrow("maxNameBytes");
    body.setAttribute("lang", "x");
    expect(observer.takeRecords()).toEqual([]); // nothing was registered
  });

  it("belongs to the environment it first observes", () => {
    const one = watched();
    const two = watched();
    const observer = new one.window.MutationObserver(() => {});
    observer.observe(one.body, ALL);
    observer.disconnect();
    expect(() => observer.observe(two.body, ALL)).toThrow(DomError);
  });

  it("refuses to observe without a scheduler, rather than never calling", () => {
    const window = env() as any;
    const observer = new window.MutationObserver(() => {});
    expect(() => observer.observe(window.document.body, ALL)).toThrow(DomRefusedError);
    window.document.body.lang = "x";
    expect(observer.takeRecords()).toEqual([]);
  });

  it("refuses a scheduler that is not one", () => {
    for (const scheduler of [null, 1, {}, { microtask() {} }, { frame() {} }]) {
      expect(() => createDomEnvironment({ window: {}, scheduler: scheduler as any })).toThrow(TypeError);
    }
  });

  it("cannot be changed from inside the meter", () => {
    let attempt: (() => void) | null = null;
    const caught: unknown[] = [];
    const { window, body } = watched({}, {
      step: () => {
        const run = attempt;
        attempt = null;
        if (run !== null) caught.push(thrownBy(run));
      },
    });
    const seen = observe(window, body, ALL);
    for (const call of [
      () => seen.observer.observe(body, ALL),
      () => seen.observer.disconnect(),
    ]) {
      attempt = call;
      body.setAttribute("lang", "x");
    }
    expect(caught.map((error) => error instanceof DomRefusedError)).toEqual([true, true]);
  });
});

describe("MutationObserver: CWE-248, a faulty callback, scheduler or meter", () => {
  it("reports a callback that throws and tells the others", () => {
    const { window, scheduler, errors, body } = watched();
    const bad = new window.MutationObserver(() => {
      throw new Error("callback");
    });
    bad.observe(body, ALL);
    const good = observe(window, body, ALL);
    body.setAttribute("lang", "x");
    scheduler.run();
    expect([String(errors[0]), good.calls]).toEqual(["Error: callback", [1]]);
  });

  it("keeps the change and asks again if the scheduler throws", () => {
    const { window, scheduler, errors, body } = watched();
    const seen = observe(window, body, ALL);
    scheduler.fault = "throw";
    body.setAttribute("lang", "x");
    expect([body.getAttribute("lang"), String(errors[0]), seen.calls]).toEqual(["x", "Error: no queue", []]);
    scheduler.fault = null;
    body.setAttribute("lang", "y");
    scheduler.run();
    expect(seen.calls).toEqual([2]);
  });

  it("refuses a scheduler that runs the job at once: no callback sees a change half told", () => {
    const { window, scheduler, errors, body } = watched();
    const seen = observe(window, body, ALL);
    scheduler.fault = "now";
    body.setAttribute("lang", "x");
    expect([errors[0] instanceof DomRefusedError, seen.calls]).toEqual([true, []]);
  });

  it("asks again after a scheduler that ran the job early and said nothing", () => {
    let early = true;
    const queued: (() => void)[] = [];
    let calls = 0;
    const window = createDomEnvironment({
      window: {},
      scheduler: {
        microtask: (job) => {
          if (early) expect(job).toThrow(DomRefusedError);
          else queued.push(job);
        },
        frame: () => () => {},
      },
    }) as any;
    new window.MutationObserver((records: any[]) => (calls += records.length)).observe(window.document.body, ALL);
    window.document.body.setAttribute("lang", "a");
    early = false;
    window.document.body.setAttribute("lang", "b");
    for (const job of queued) job();
    expect(calls).toBe(2);
  });

  it("delivers once if the job is run twice", () => {
    const { window, scheduler, body } = watched();
    let calls = 0;
    new window.MutationObserver(() => {
      if (++calls === 1) body.setAttribute("lang", "again"); // owed to the next turn
    }).observe(body, ALL);
    body.setAttribute("lang", "x");
    const [job] = scheduler.microtasks;
    job();
    job();
    expect(calls).toBe(1);
  });

  it("gives the scheduler no way to change the tree while asked", () => {
    const errors: unknown[] = [];
    let body: any = null;
    const window = createDomEnvironment({
      window: {},
      scheduler: { microtask: () => body.setAttribute("title", "t"), frame: () => () => {} },
      reportError: (error) => errors.push(error),
    }) as any;
    body = window.document.body;
    new window.MutationObserver(() => {}).observe(body, ALL);
    body.setAttribute("lang", "x");
    expect([errors[0] instanceof DomRefusedError, body.hasAttribute("title")]).toEqual([true, false]);
  });

  it("completes a change before a meter's error is heard", () => {
    let armed = false;
    const { window, body, document } = watched({}, {
      step: () => {
        if (armed) throw new Error("meter");
      },
    });
    const seen = observe(window, body, ALL);
    const div = document.createElement("div");
    armed = true;
    expect(() => body.appendChild(div)).toThrow("meter");
    armed = false;
    expect([div.parentNode, seen.observer.takeRecords().length]).toEqual([body, 1]);
  });
});

describe("MutationObserver: CWE-400, CWE-770 and CWE-835, its budgets", () => {
  const over = (limit: string, run: () => unknown): void => {
    const error = thrownBy(run) as DomBudgetError;
    expect([error instanceof DomBudgetError, error.limit]).toEqual([true, limit]);
  };

  it("bounds observed pairs", () => {
    const { window, body, document } = watched({ maxMutationObservers: 2 });
    const a = observe(window, body, ALL);
    observe(window, document, ALL);
    a.observer.observe(body, ALL); // the same pair again costs nothing
    over("maxMutationObservers", () => a.observer.observe(document, ALL));
    a.observer.disconnect();
    a.observer.observe(document, ALL);
  });

  it("refuses a change to what is watched while the queue is full, and nothing else", () => {
    const { window, body, document } = watched({ maxMutationRecords: 3 });
    const text = body.appendChild(document.createTextNode("t"));
    const child = body.appendChild(document.createElement("p"));
    const seen = observe(window, body, ALL);
    for (let i = 0; i < 3; i++) body.setAttribute("lang", `${i}`);
    over("maxMutationRecords", () => body.setAttribute("lang", "no"));
    over("maxMutationRecords", () => body.removeAttribute("lang"));
    over("maxMutationRecords", () => body.appendChild(document.createElement("i")));
    over("maxMutationRecords", () => body.removeChild(child));
    over("maxMutationRecords", () => (body.textContent = "x"));
    over("maxMutationRecords", () => (body.innerHTML = "x"));
    over("maxMutationRecords", () => (text.data = "no"));
    over("maxMutationRecords", () => document.documentElement.appendChild(child));
    expect([body.getAttribute("lang"), text.data, body.childNodes.length]).toEqual(["2", "t", 2]);
    // What nobody watches is free: the head, and a detached tree.
    document.head.setAttribute("lang", "x");
    document.createElement("div").appendChild(document.createElement("i"));
    seen.observer.takeRecords();
    body.setAttribute("lang", "yes"); // room again
  });

  it("counts the nodes a record lists, and gives them back on delivery", () => {
    const { window, scheduler, body } = watched({ maxMutationRecords: 4 });
    const seen = observe(window, body, ALL);
    body.innerHTML = "<i></i><i></i><i></i>"; // one record, four units
    over("maxMutationRecords", () => body.setAttribute("lang", "x"));
    scheduler.run();
    body.setAttribute("lang", "x");
    expect(seen.calls).toEqual([1]);
  });

  it("bounds the old values it keeps", () => {
    const { window, body } = watched({ maxMutationOldValueBytes: 8 });
    const seen = observe(window, body, { attributes: true, attributeOldValue: true });
    body.setAttribute("title", "123456789");
    body.setAttribute("title", "x"); // keeps nine bytes: one past, by one change
    over("maxMutationOldValueBytes", () => body.setAttribute("title", "no"));
    seen.observer.takeRecords();
    body.setAttribute("title", "yes");
  });

  it("does not count turns that did not cause each other", () => {
    const { window, scheduler, errors, body } = watched({ maxMutationDeliveryChain: 2 });
    const seen = observe(window, body, ALL);
    for (let i = 0; i < 6; i++) {
      body.setAttribute("lang", `${i}`);
      scheduler.run();
    }
    expect([seen.calls.length, errors]).toEqual([6, []]);
  });

  it("stops a callback that changes what it watches, for ever", () => {
    const { window, scheduler, errors, body } = watched({ maxMutationDeliveryChain: 5 });
    let turns = 0;
    new window.MutationObserver(() => body.setAttribute("lang", `${++turns}`)).observe(body, ALL);
    body.setAttribute("lang", "0");
    let steps = 0;
    while (scheduler.run() > 0 && steps++ < 100);
    expect([turns, (errors[0] as DomBudgetError).limit]).toEqual([5, "maxMutationDeliveryChain"]);
    // The next change starts a new chain.
    body.setAttribute("lang", "again");
    scheduler.run();
    expect(turns).toBe(6);
  });

  it("charges the walk for observers to the task", () => {
    let work = 0;
    const { window, body, document } = watched({}, { step: (n) => void (work += n) });
    const deep = body.appendChild(document.createElement("div")).appendChild(document.createElement("div"));
    observe(window, body, ALL);
    work = 0;
    deep.setAttribute("lang", "x");
    expect(work >= 4).toBe(true); // the node, its parent, body with its observer, and up
  });
});
