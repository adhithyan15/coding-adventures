/**
 * # What one environment keeps
 *
 * Every node, and the window's hidden event target, points at one `Realm`:
 * the environment's limits, its counters, its focused element, and the
 * behaviour the tree itself does not implement.
 *
 * ```text
 *   createDomEnvironment ──► Realm { budget, step, report, behaviour }
 *                              ▲                             │
 *            node / window ────┘                             ▼
 *        el.focus(), target.dispatchEvent()  ──►  dispatch.ts, focus.ts, …
 * ```
 *
 * The behaviour is **injected**. The node classes only ask the realm to
 * dispatch or focus, so they import nothing that imports them back.
 */
import { DomRefusedError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";
import type { Step } from "./meter.js";
import type { Element } from "./element.js";
import type { EventTarget } from "./target.js";

export interface Behaviour {
  dispatch(realm: Realm, target: EventTarget, event: unknown): boolean;
  focus(realm: Realm, element: Element): void;
  blur(realm: Realm, element: Element): void;
  tabIndex(element: Element): number;
  setChecked(realm: Realm, input: Element, checked: boolean): void;
  reset(realm: Realm, form: Element): void;
}

export class Realm {
  readonly budget: DomEnvBudget;
  readonly behaviour: Behaviour;
  /** Told what a listener threw. */
  readonly report: (error: unknown) => void;
  /** What `document.defaultView` is; the far end of every connected path. */
  readonly window: object;
  readonly #step: Step;
  /** True while the injected meter runs. */
  #metering = false;
  /** Dispatches on the stack now. */
  depth = 0;
  /** Dispatches not yet finished, their default actions included. */
  running = 0;
  /** Dispatches made since the outermost one of these began. */
  dispatched = 0;
  /** Events dispatched so far; stands in for `timeStamp` without a clock. */
  sequence = 0;
  focused: Element | null = null;
  /** Bumped by every focus change, so that an overtaken one can stop. */
  focusChanges = 0;

  constructor(budget: DomEnvBudget, step: Step, window: object, report: (error: unknown) => void, behaviour: Behaviour) {
    this.budget = budget;
    this.#step = step;
    this.window = window;
    this.report = report;
    this.behaviour = behaviour;
  }

  /** Report work to the meter. Reads made by the meter are not reported back. */
  work(amount: number): void {
    if (this.#metering) return;
    this.#metering = true;
    try {
      this.#step(amount);
    } finally {
      this.#metering = false;
    }
  }

  /**
   * The meter is the caller's code, run in the middle of an operation whose
   * checks have been made. A change from inside it could undo them, so every
   * change is refused while it runs (CWE-367, CWE-835).
   */
  refuseWhileMetering(): void {
    if (this.#metering) throw new DomRefusedError("a change made from inside the meter");
  }
}

Object.freeze(Realm.prototype);
Object.freeze(Realm);
