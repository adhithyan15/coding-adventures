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
 *
 * ## Tasks
 *
 * A **task** is one outermost `dispatchEvent`, `focus()`, `blur()` or
 * `form.reset()`, with everything that happens inside it: nested dispatches
 * and default actions. A task may make only `maxDispatchesPerTask` dispatches
 * and do `maxWorkPerTask` steps of work (the steps the meter hears), so that
 * listeners cannot multiply a linear walk into a quadratic one, or worse
 * (CWE-400, CWE-407). Work outside any task is one operation, which the tree's
 * own limits bound, and is not counted.
 */
import { DomBudgetError, DomRefusedError } from "./errors.js";
import type { CSSStyleDeclaration } from "./style.js";
import type { DomEnvBudget } from "./budget.js";
import type { Step } from "./meter.js";
import type { Element } from "./element.js";
import { RadioIndex } from "./radios.js";
import { MutationHub } from "./observers.js";
import { AnimationFrames } from "./window.js";
import type { Scheduler } from "./scheduler.js";
import type { EventTarget } from "./target.js";
import type { HTMLOptionsCollection } from "./forms.js";
import type { Node, NodeList } from "./node.js";

export interface Behaviour {
  /** `reserved` marks an event whose room in the task was taken beforehand. */
  dispatch(realm: Realm, target: EventTarget, event: unknown, reserved?: boolean): boolean;
  focus(realm: Realm, element: Element): void;
  blur(realm: Realm, element: Element): void;
  tabIndex(element: Element): number;
  click(realm: Realm, element: Element): void;
  setChecked(realm: Realm, input: Element, checked: boolean): void;
  setSelected(realm: Realm, option: Element, selected: boolean): void;
  selectValue(realm: Realm, select: Element): string;
  setSelectValue(realm: Realm, select: Element, value: string): void;
  options(realm: Realm, select: Element): HTMLOptionsCollection;
  formOf(realm: Realm, element: Element): Element | null;
  labels(realm: Realm, control: Element): NodeList;
  reset(realm: Realm, form: Element): void;
  /** `data` is what the attribute is about to hold; `null` if removed. */
  attributeChanging(realm: Realm, element: Element, name: string, data: string | null): void;
  attributeChanged(realm: Realm, element: Element, name: string, old: string | null): void;
  inserted(realm: Realm, nodes: readonly Node[]): void;
  detached(realm: Realm, node: Node): void;
  formsMoved(realm: Realm, moved: readonly Node[], root: Node): void;
  serialize(realm: Realm, element: Element, outer: boolean): string;
  setInnerHTML(realm: Realm, element: Element, value: unknown): void;
  style(realm: Realm, element: Element): CSSStyleDeclaration;
  matches(realm: Realm, element: Element, selectors: string): boolean;
  closest(realm: Realm, element: Element, selectors: string): Element | null;
  querySelector(realm: Realm, root: Node, selectors: string): Element | null;
  querySelectorAll(realm: Realm, root: Node, selectors: string): NodeList;
  removed(realm: Realm, parent: Node): void;
}

/**
 * Keep `reporter`'s error with the one about to be thrown, as its `cause`. An
 * error that already has one keeps it, and a thrown primitive cannot take one.
 */
export function attachCause(error: unknown, reporter: unknown): void {
  if (typeof error !== "object" || error === null) return;
  if (!Object.isExtensible(error) || Object.hasOwn(error, "cause")) return;
  Object.defineProperty(error, "cause", { value: reporter, configurable: true, writable: true });
}

export class Realm {
  readonly budget: DomEnvBudget;
  readonly behaviour: Behaviour;
  /** Told what a listener threw. */
  readonly report: (error: unknown) => void;
  /** What `document.defaultView` is; the far end of every connected path. */
  readonly window: object;
  readonly #step: Step;
  /** True while the injected meter, or a signal's `aborted`, runs. */
  #metering = false;
  /** Dispatches on the stack now. */
  depth = 0;
  /** Entries into {@link task} not yet finished. */
  #running = 0;
  /** Dispatches and steps of work of the task under way. */
  #dispatched = 0;
  #worked = 0;
  /** What `report` itself threw first in this task. */
  #failure: { error: unknown } | null = null;
  /** Events dispatched so far; stands in for `timeStamp` without a clock. */
  sequence = 0;
  focused: Element | null = null;
  /** The checked radios of this environment's trees. */
  readonly radios = new RadioIndex<Element, Node>();
  /** What this environment observes, and the records waiting to be read. */
  readonly mutations: MutationHub = new MutationHub(this);
  /** The animation frames asked for and not yet run. */
  readonly frames: AnimationFrames = new AnimationFrames(this);
  /** Errors met half way through a change, to report once it is whole. */
  readonly #deferred: unknown[] = [];
  /** True while {@link unbounded} runs. */
  #unbounded = false;
  /** Where "later" comes from; `null` if none was injected. */
  readonly scheduler: Scheduler | null;
  /** Entries into {@link finishing} not yet finished. */
  #finishing = 0;
  /** What the meter threw first while a change was being finished. */
  #owed: { error: unknown } | null = null;
  /** Bumped by every focus change, so that an overtaken one can stop. */
  focusChanges = 0;

  constructor(
    budget: DomEnvBudget,
    step: Step,
    window: object,
    report: (error: unknown) => void,
    behaviour: Behaviour,
    scheduler: Scheduler | null,
  ) {
    this.scheduler = scheduler;
    this.budget = budget;
    this.#step = step;
    this.window = window;
    this.report = report;
    this.behaviour = behaviour;
  }

  /**
   * Run `run` as part of the task under way, or as a new one. If `report`
   * threw during it, the first such error is thrown once the outermost entry
   * has finished, so that no listener is skipped on its account. If the task
   * itself fails, its own error is thrown, with the reporter's as its `cause`.
   */
  task<T>(run: () => T): T {
    if (this.#running === 0) {
      this.#dispatched = this.#worked = 0;
      this.#failure = null;
    }
    this.#running++;
    let result: T;
    try {
      result = run();
    } catch (error) {
      if (this.#running === 1 && this.#failure !== null) attachCause(error, this.#failure.error);
      throw error;
    } finally {
      this.#running--;
    }
    if (this.#running === 0 && this.#failure !== null) {
      const { error } = this.#failure;
      this.#failure = null;
      throw error;
    }
    return result;
  }

  /**
   * Refuse a change whose walk must finish once it starts, if the task's work
   * is already spent.
   */
  ready(): void {
    const { maxWorkPerTask } = this.budget;
    if (!this.#unbounded && this.#running > 0 && this.#worked > maxWorkPerTask) {
      throw new DomBudgetError("maxWorkPerTask", maxWorkPerTask);
    }
  }

  /**
   * Take room for `events` dispatches, made one after another at the next
   * level down. Refuses before anything changes, so that a change which fires
   * several events happens whole or not at all.
   */
  take(events: number): void {
    const { maxDispatchDepth, maxDispatchesPerTask, maxWorkPerTask } = this.budget;
    if (this.depth >= maxDispatchDepth) throw new DomBudgetError("maxDispatchDepth", maxDispatchDepth);
    if (this.#dispatched + events > maxDispatchesPerTask) {
      throw new DomBudgetError("maxDispatchesPerTask", maxDispatchesPerTask);
    }
    if (this.#worked > maxWorkPerTask) throw new DomBudgetError("maxWorkPerTask", maxWorkPerTask);
    this.#dispatched += events;
  }

  /**
   * Apply a change that takes several steps. A meter that throws at work which
   * `mustFinish` is heard only once the outermost change is complete, so it
   * cannot leave a moved node nowhere or two radios checked.
   */
  finishing<T>(apply: () => T): T {
    this.#finishing++;
    let result: T;
    try {
      result = apply();
    } catch (error) {
      // The change's own error stands; a held one goes with it.
      const held = this.#finished();
      if (held !== null) attachCause(error, held.error);
      try {
        this.#flush();
      } catch (reporter) {
        attachCause(error, reporter);
      }
      throw error;
    }
    const held = this.#finished();
    try {
      this.#flush();
    } catch (reporter) {
      if (held === null) throw reporter;
      attachCause(held.error, reporter);
    }
    if (held !== null) throw held.error;
    return result;
  }

  /** Report `error` once the change under way is whole. */
  defer(error: unknown): void {
    this.#deferred.push(error);
  }

  /**
   * Report what was deferred, now that no change is half made. The reporter
   * may change nothing: a change from it could fail, and be reported, for ever.
   */
  #flush(): void {
    if (this.#finishing > 0 || this.#deferred.length === 0) return;
    const errors = this.#deferred.splice(0);
    this.task(() => this.guard(() => errors.forEach((error) => this.deliver(error))));
  }

  /**
   * Run clean-up that must not stop half way: `maxWorkPerTask` counts it but
   * does not refuse it.
   */
  unbounded<T>(run: () => T): T {
    const before = this.#unbounded;
    this.#unbounded = true;
    try {
      return run();
    } finally {
      this.#unbounded = before;
    }
  }

  /** Leave {@link finishing}; hand over what was held if that was the last. */
  #finished(): { error: unknown } | null {
    if (--this.#finishing > 0) return null;
    const held = this.#owed;
    this.#owed = null;
    return held;
  }

  /**
   * Report work to the meter, and count it against the task. Reads made by the
   * meter are not reported back. Work that `mustFinish`, the rest of a change
   * already under way, is counted but not refused; whatever comes next is.
   */
  work(amount: number, mustFinish = false): void {
    if (this.#metering) return;
    try {
      this.guard(() => this.#step(amount));
    } catch (error) {
      if (!mustFinish || this.#finishing === 0) throw error;
      this.#owed ??= { error };
    }
    if (this.#running === 0) return;
    this.#worked += amount;
    const { maxWorkPerTask } = this.budget;
    if (!mustFinish && !this.#unbounded && this.#worked > maxWorkPerTask) throw new DomBudgetError("maxWorkPerTask", maxWorkPerTask);
  }

  /** Give a listener's error to `report`, with no `this`. */
  deliver(error: unknown): void {
    const { report } = this;
    try {
      report(error);
    } catch (thrown) {
      this.#failure ??= { error: thrown };
    }
  }

  /** Run code of the caller's from which nothing may be changed. */
  guard<T>(run: () => T): T {
    const before = this.#metering;
    this.#metering = true;
    try {
      return run();
    } finally {
      this.#metering = before;
    }
  }

  /**
   * The meter and a signal's `aborted` are the caller's code, run in the middle
   * of an operation whose checks have been made. A change from inside one could
   * undo them, so every change is refused while it runs (CWE-367, CWE-835).
   */
  refuseWhileMetering(): void {
    if (this.#metering) throw new DomRefusedError("a change made from inside the meter or a signal");
  }
}

Object.freeze(attachCause);
Object.freeze(Realm.prototype);
Object.freeze(Realm);
