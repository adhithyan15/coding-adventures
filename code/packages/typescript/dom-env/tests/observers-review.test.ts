/** The findings of the slice 7 review, each held down by a test. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DEFAULT_DOM_ENV_BUDGET } from "../src/budget.js";
import { createDomEnvironment, DomBudgetError, DomRefusedError, resetDocument } from "../src/index.js";
import type { DomEnvBudget, DomEnvMeter, DomEnvScheduler } from "../src/index.js";
import { Realm } from "../src/realm.js";
import { FakeScheduler } from "./fake-scheduler.js";
import { thrownBy } from "./support.js";

interface Made {
  budget?: Partial<DomEnvBudget>;
  meter?: DomEnvMeter;
  scheduler?: DomEnvScheduler;
  reportError?: (error: unknown) => void;
}

function made(options: Made = {}): any {
  const scheduler = new FakeScheduler();
  const errors: unknown[] = [];
  const window = createDomEnvironment({
    window: {},
    scheduler,
    reportError: (error) => errors.push(error),
    ...options,
  });
  return { window, scheduler, errors, document: window.document, body: window.document.body };
}

const ALL = { childList: true, attributes: true, characterData: true, subtree: true };

/** Observe `target`, collecting every record. */
function collect(window: any, target: any, options: object = ALL): { observer: any; records: any[] } {
  const records: any[] = [];
  const observer = new window.MutationObserver((given: any[]) => records.push(...given));
  observer.observe(target, options);
  return { observer, records };
}

describe("LOW-1, CWE-367: a failing scheduler is reported once the change is whole", () => {
  for (const fault of ["throw", "now"] as const) {
    it(`holds with a scheduler that ${fault === "now" ? "runs at once" : "throws"}`, () => {
      let report: (error: unknown) => void = () => {};
      const { window, scheduler, body, document } = made({ reportError: (error) => report(error) });
      const p = body.appendChild(document.createElement("p"));
      const ul = body.appendChild(document.createElement("ul"));
      const span = p.appendChild(document.createElement("span"));
      const seen = collect(window, body);
      scheduler.fault = fault;
      const heard: unknown[] = [];
      report = (error) => {
        heard.push(error);
        p.appendChild(span); // refused: the reporter may change nothing
      };
      expect(() => ul.appendChild(span)).toThrow(DomRefusedError);
      // Leaving `p` and joining `ul` each found the scheduler broken.
      expect(heard.length).toBe(2);
      expect([span.parentNode, [...p.childNodes].length, [...ul.childNodes].length]).toEqual([ul, 0, 1]);
      expect(seen.observer.takeRecords().length).toBe(2);
    });
  }

  it("loses no held error, whatever else goes wrong", () => {
    const heard: unknown[] = [];
    const reporter = new Error("reporter");
    const realm = new Realm(DEFAULT_DOM_ENV_BUDGET, () => {
      throw new Error("meter");
    }, {}, (error) => {
      heard.push(error);
      throw reporter;
    }, {} as never, null);
    const held = new Error("held");
    // A change that fails after deferring: its own error, the reporter's as cause.
    const change = new Error("change");
    const failed = thrownBy(() =>
      realm.finishing(() => {
        realm.defer(held);
        throw change;
      }),
    ) as Error;
    expect([failed, failed.cause, heard]).toEqual([change, reporter, [held]]);
    // A change that succeeds, with a meter's error owed as well.
    const owed = thrownBy(() =>
      realm.finishing(() => {
        realm.defer(held);
        realm.work(1, true);
      }),
    ) as Error;
    expect([owed.message, owed.cause]).toEqual(["meter", reporter]);
    expect(thrownBy(() => realm.finishing(() => realm.defer(held)))).toBe(reporter);
    expect(heard.length).toBe(3);
  });
});

describe("LOW-2, CWE-755: every committed change has its record", () => {
  it("records an attribute though the meter throws after it is set", () => {
    for (const [tag, name] of [["div", "id"], ["select", "multiple"], ["div", "class"]]) {
      let target: any = null;
      const { window, body, document } = made({
        meter: {
          step: () => {
            if (target?.hasAttribute(name)) throw new Error("meter");
          },
        },
      });
      const element = body.appendChild(document.createElement(tag));
      const seen = collect(window, body);
      target = element;
      expect(() => element.setAttribute(name, "x")).toThrow("meter");
      target = null;
      const records = seen.observer.takeRecords();
      expect([tag, records.length, records[0]?.attributeName]).toEqual([tag, 1, name]);
    }
  });
});

describe("LOW-3, CWE-770: a record is charged for all it keeps", () => {
  const limitAfter = (rounds: () => void): [string, number] => {
    let count = 0;
    const error = thrownBy(() => {
      for (; count < 1000; count++) rounds();
    }) as DomBudgetError;
    return [error?.limit, count];
  };

  it("refuses a loop that never yields, however large what it removes", () => {
    const { window, body } = made();
    collect(window, body);
    const markup = "<b><i></i></b>".repeat(500);
    const [limit, rounds] = limitAfter(() => (body.innerHTML = markup));
    expect([limit, rounds < 101]).toEqual(["maxMutationRecords", true]);
  });

  it("counts the text of a removed subtree", () => {
    const { window, body, document } = made({ budget: { maxMutationRecordBytes: 10_000 } });
    collect(window, body, { childList: true });
    const [limit, rounds] = limitAfter(() => {
      const div = document.createElement("div");
      div.textContent = "x".repeat(1000);
      body.appendChild(div);
      body.removeChild(div);
    });
    expect([limit, rounds]).toEqual(["maxMutationRecordBytes", 11]);
  });
});

describe("LOW-4, CWE-835: a long chain stops those that feed it, not the others", () => {
  const run = (scheduler: FakeScheduler): void => {
    for (let i = 0; i < 100 && scheduler.run() > 0; i++);
  };

  it("keeps delivering to an observer that changes nothing", () => {
    const { window, scheduler, errors, body } = made({ budget: { maxMutationDeliveryChain: 5 } });
    let turns = 0;
    new window.MutationObserver(() => body.setAttribute("lang", `${++turns}`)).observe(body, ALL);
    const innocent = collect(window, body);
    body.setAttribute("lang", "0");
    run(scheduler);
    // Every change reached it: the first, and one from each of the looper's turns.
    expect([turns, innocent.records.length]).toEqual([5, 6]);
    expect(errors.map((error: unknown) => (error as DomBudgetError).limit)).toEqual(["maxMutationDeliveryChain"]);
  });

  it("stops two that feed each other", () => {
    const { window, scheduler, errors, body, document } = made({ budget: { maxMutationDeliveryChain: 4 } });
    const a = body.appendChild(document.createElement("a"));
    const b = body.appendChild(document.createElement("b"));
    let turns = 0;
    const feed = (other: any): object => new window.MutationObserver(() => other.setAttribute("lang", `${++turns}`));
    (feed(b) as any).observe(a, ALL);
    (feed(a) as any).observe(b, ALL);
    a.setAttribute("lang", "go");
    run(scheduler);
    expect([turns, errors.length]).toEqual([4, 1]);
  });

  it("stops everyone at twice the limit, when each turn brings a new observer", () => {
    const { window, scheduler, errors, body } = made({ budget: { maxMutationDeliveryChain: 3 } });
    let turns = 0;
    const renew = (): void => {
      const observer = new window.MutationObserver(() => {
        observer.disconnect();
        renew();
        body.setAttribute("lang", `${++turns}`);
      });
      observer.observe(body, ALL);
    };
    renew();
    body.setAttribute("lang", "0");
    run(scheduler);
    expect([turns, (errors[0] as DomBudgetError).limit]).toEqual([6, "maxMutationDeliveryChain"]);
  });
});

describe("LOW-5: resetDocument leaves nothing for the next test", () => {
  it("drops records, observations and frames, though the queue is full", () => {
    const { window, scheduler, body, document } = made({ budget: { maxMutationRecords: 2 } });
    const seen = collect(window, body);
    const inHead = collect(window, document.head);
    const detached = document.createElement("div");
    const apart = collect(window, detached);
    const forgotten = document.createElement("div");
    const gone = collect(window, forgotten);
    body.setAttribute("lang", "a");
    body.appendChild(document.createElement("p"));
    let ran = 0;
    window.requestAnimationFrame(() => ran++);
    expect(() => body.setAttribute("lang", "b")).toThrow("maxMutationRecords");

    resetDocument(document);
    expect([body.childNodes.length, document.head.childNodes.length]).toEqual([0, 0]);
    scheduler.run();
    scheduler.tick(1);
    expect([ran, scheduler.withdrawn, seen.records, seen.observer.takeRecords()]).toEqual([0, 1, [], []]);
    body.setAttribute("lang", "c");
    document.head.setAttribute("lang", "c");
    detached.setAttribute("lang", "c");
    expect([seen, inHead, apart].map(({ observer }) => observer.takeRecords().length)).toEqual([0, 0, 0]);
    // Each may be used again, the detached one included.
    apart.observer.observe(detached, ALL);
    seen.observer.observe(body, ALL);
    detached.setAttribute("lang", "d");
    body.setAttribute("lang", "d");
    forgotten.setAttribute("lang", "d"); // watched again elsewhere, not here
    scheduler.run();
    expect([seen.records.length, apart.records.length, gone.records, gone.observer.takeRecords()]).toEqual([1, 1, [], []]);
  });

  it("frees the places its observations took", () => {
    const { window, body, document } = made({ budget: { maxMutationObservers: 2 } });
    collect(window, body);
    collect(window, document.head);
    resetDocument(document);
    collect(window, body);
    collect(window, document.head);
  });

  it("is not stopped by a task that has spent its work", () => {
    const { window, body, document } = made({ budget: { maxWorkPerTask: 40 } });
    const select = body.appendChild(document.createElement("select"));
    select.appendChild(document.createElement("option"));
    document.head.appendChild(document.createElement("title"));
    for (let i = 0; i < 40; i++) body.appendChild(document.createElement("i"));
    let failure: unknown = "not run";
    body.addEventListener("x", () => {
      body.classList.add(..."abcdefghijklmnopqrstuvwxyz".split(""));
      thrownBy(() => {
        for (let i = 0; i < 100; i++) body.classList.contains(`${i}`), body.classList.add(`c${i}`);
      });
      failure = thrownBy(() => resetDocument(document));
    });
    body.dispatchEvent(new window.Event("x"));
    expect([failure, body.childNodes.length, document.head.childNodes.length]).toEqual([undefined, 0, 0]);
  });

  it("reports a frame that will not be withdrawn, and withdraws the rest", () => {
    let withdrawn = 0;
    const { window, errors, body, document } = made({
      scheduler: {
        microtask: () => {},
        frame: () => () => {
          if (++withdrawn === 1) throw new Error("stuck");
        },
      },
    });
    window.requestAnimationFrame(() => {});
    window.requestAnimationFrame(() => {});
    body.appendChild(document.createElement("p"));
    resetDocument(document);
    expect([withdrawn, String(errors[0]), body.childNodes.length]).toEqual([2, "Error: stuck", 0]);
  });

  it("from inside a delivery, leaves the others of that turn nothing", () => {
    const { window, scheduler, body, document } = made();
    new window.MutationObserver(() => resetDocument(document)).observe(body, ALL);
    const later = collect(window, body);
    body.setAttribute("lang", "x");
    scheduler.run();
    expect(later.records).toEqual([]);
    // The queue's count is back at nothing, not below it.
    const after = collect(window, body);
    body.setAttribute("lang", "y");
    expect(after.observer.takeRecords().length).toBe(1);
  });
});

describe("INFO: observed pairs are counted by tree", () => {
  it("lets go of those on trees that are dropped", () => {
    const { window, document } = made({ budget: { maxMutationObservers: 3 } });
    for (let i = 0; i < 100; i++) {
      new window.MutationObserver(() => {}).observe(document.createElement("div"), ALL);
    }
  });

  it("refuses a move that would overfill a tree, changing nothing", () => {
    const { window, body, document } = made({ budget: { maxMutationObservers: 1 } });
    collect(window, body);
    const div = document.createElement("div");
    const apart = collect(window, div);
    const error = thrownBy(() => body.appendChild(div)) as DomBudgetError;
    expect([error.limit, div.parentNode]).toEqual(["maxMutationObservers", null]);
    apart.observer.disconnect();
    body.appendChild(div);
    // Within a tree, a move adds nothing.
    document.documentElement.appendChild(div);
  });
});
