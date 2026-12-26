/**
 * # `MutationObserver` (BR05 §9, slice 7)
 *
 * An observer asks to hear of changes to a node, or to everything below it:
 *
 * ```text
 *   change ──► walk from the node up to its root, collecting observers
 *          ──► one record in each observer's queue
 *          ──► one microtask, asked of the injected scheduler
 *   microtask ──► each observer with records: callback(records, observer)
 * ```
 *
 * One **hub** per environment counts everything, so every queue is bounded:
 *
 * | limit | what it stops | CWE |
 * |---|---|---|
 * | `maxMutationObservers` | observed (observer, node) pairs, which each change looks at | 407, 770 |
 * | `maxMutationRecords` | records and the nodes they list, waiting to be read | 400, 770 |
 * | `maxMutationOldValueBytes` | old values kept by those records | 400, 770 |
 * | `maxMutationDeliveryChain` | callbacks that change what they observe, for ever | 835 |
 *
 * The queue limits are checked **before** a change, so a refused change leaves
 * the tree as it was. One change may pass them by what it records itself.
 *
 * Not built: transient observers. In a browser a node removed from an observed
 * subtree is still watched until the next delivery; here it is not.
 */
import { DomBudgetError, DomError, DomRefusedError } from "./errors.js";
import { makeLive } from "./lists.js";
import { utf8LengthUpTo, withinBytes } from "./names.js";
import { NodeList, parentOf, setWatchers, watchersOf } from "./node.js";
import type { Node } from "./node.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";

export interface MutationObserverInit {
  childList?: boolean;
  attributes?: boolean;
  characterData?: boolean;
  subtree?: boolean;
  attributeOldValue?: boolean;
  characterDataOldValue?: boolean;
  attributeFilter?: string[];
}

export interface MutationRecord {
  readonly type: "childList" | "attributes" | "characterData";
  readonly target: Node;
  readonly addedNodes: NodeList;
  readonly removedNodes: NodeList;
  readonly previousSibling: Node | null;
  readonly nextSibling: Node | null;
  readonly attributeName: string | null;
  readonly attributeNamespace: null;
  readonly oldValue: string | null;
}

export type MutationCallback = (records: MutationRecord[], observer: MutationObserver) => void;

interface Options {
  readonly childList: boolean;
  readonly attributes: boolean;
  readonly characterData: boolean;
  readonly subtree: boolean;
  readonly attributeOldValue: boolean;
  readonly characterDataOldValue: boolean;
  readonly attributeFilter: ReadonlySet<string> | null;
}

/** One observer's interest in one node; kept on the node. */
export interface Watcher {
  readonly observer: MutationObserver;
  readonly options: Options;
}

/** A queued record, with what it costs against the limits. */
interface Entry {
  readonly record: MutationRecord;
  readonly units: number;
  readonly bytes: number;
}

/** What one change did; the same for every observer but for `oldValue`. */
interface Change {
  readonly type: MutationRecord["type"];
  readonly target: Node;
  readonly added: readonly Node[];
  readonly removed: readonly Node[];
  readonly previous: Node | null;
  readonly next: Node | null;
  readonly name: string | null;
  readonly old: string | null;
}

const staticList = (nodes: readonly Node[]): NodeList =>
  makeLive(new NodeList(), { length: () => nodes.length, item: (index: number) => nodes[index] });

// Reached only from this module: the hub and an observer are two halves.
let queueOf: (observer: MutationObserver) => Entry[];
let notify: (observer: MutationObserver, records: MutationRecord[]) => void;

export class MutationHub {
  readonly #realm: Realm;
  /** Observed (observer, node) pairs. */
  #watched = 0;
  /** What the queued records cost. */
  #units = 0;
  #bytes = 0;
  /** Observers with records, in the order they got their first. */
  readonly #pending = new Set<MutationObserver>();
  /** The job asked for and not yet run; only it may deliver. */
  #owed: (() => void) | null = null;
  /** Deliveries in a row, each caused by the one before. */
  #chain = 0;

  constructor(realm: Realm) {
    this.#realm = realm;
  }

  /** Refuse a change to an observed node while the queues are full. */
  room(node: Node): void {
    if (this.#watched === 0) return;
    const { maxMutationRecords, maxMutationOldValueBytes } = this.#realm.budget;
    const full: "maxMutationRecords" | "maxMutationOldValueBytes" | null =
      this.#units >= maxMutationRecords
        ? "maxMutationRecords"
        : this.#bytes > maxMutationOldValueBytes
          ? "maxMutationOldValueBytes"
          : null;
    if (full === null) return;
    for (let at: Node | null = node; at !== null; at = parentOf(at)) {
      if (watchersOf(at) !== null) throw new DomBudgetError(full, this.#realm.budget[full]);
    }
  }

  childList(target: Node, added: readonly Node[], removed: readonly Node[], previous: Node | null, next: Node | null): void {
    if (this.#watched === 0 || added.length + removed.length === 0) return;
    this.#record({ type: "childList", target, added, removed, previous, next, name: null, old: null });
  }

  attributes(target: Node, name: string, old: string | null): void {
    if (this.#watched === 0) return;
    this.#record({ type: "attributes", target, added: [], removed: [], previous: null, next: null, name, old });
  }

  characterData(target: Node, old: string): void {
    if (this.#watched === 0) return;
    this.#record({ type: "characterData", target, added: [], removed: [], previous: null, next: null, name: null, old });
  }

  /** Queue a record for every interested observer, once each. */
  #record(change: Change): void {
    // The change is made: what a meter throws here is heard after it.
    this.#realm.finishing(() => {
      const { type, target, name } = change;
      /** Each interested observer, and whether it wants the old value. */
      const interested = new Map<MutationObserver, boolean>();
      let visited = 0;
      for (let at: Node | null = target; at !== null; at = parentOf(at)) {
        for (const { observer, options } of watchersOf(at) ?? []) {
          visited++;
          if ((at !== target && !options.subtree) || !options[type]) continue;
          if (name !== null && options.attributeFilter !== null && !options.attributeFilter.has(name)) continue;
          const wantsOld =
            (type === "attributes" && options.attributeOldValue) ||
            (type === "characterData" && options.characterDataOldValue);
          interested.set(observer, wantsOld || interested.get(observer) === true);
        }
        visited++;
      }
      this.#realm.work(visited, true);
      if (interested.size === 0) return;
      const added = staticList(change.added);
      const removed = staticList(change.removed);
      for (const [observer, wantsOld] of interested) {
        const oldValue = wantsOld ? change.old : null;
        const record: MutationRecord = Object.freeze({
          type,
          target,
          addedNodes: added,
          removedNodes: removed,
          previousSibling: change.previous,
          nextSibling: change.next,
          attributeName: name,
          attributeNamespace: null,
          oldValue,
        });
        const units = 1 + change.added.length + change.removed.length;
        const bytes = oldValue === null ? 0 : utf8LengthUpTo(oldValue, this.#realm.budget.maxMutationOldValueBytes);
        this.#units += units;
        this.#bytes += bytes;
        queueOf(observer).push({ record, units, bytes });
        this.#pending.add(observer);
      }
      this.#schedule();
    });
  }

  /** Ask for one microtask, if none is owed. */
  #schedule(): void {
    if (this.#owed !== null) return;
    const scheduler = this.#realm.scheduler!; // `observe` refused without one
    let asking = true;
    let early = false;
    const job = Object.freeze((): void => {
      // Run at once, it would call back into a change half told.
      if (asking) {
        early = true;
        throw new DomRefusedError("a scheduler that runs a job at once");
      }
      this.#deliver(job);
    });
    try {
      // The scheduler is the caller's code: it may change nothing.
      this.#realm.guard(() => scheduler.microtask(job));
      // If it ran the job early and kept quiet, the next change asks again.
      this.#owed = early ? null : job;
    } catch (error) {
      // The change stands; the next one asks again.
      this.#realm.deliver(error);
    } finally {
      asking = false;
    }
  }

  /** The microtask: every observer with records hears them. */
  #deliver(job: () => void): void {
    // A job run twice is no longer the one owed, even if another is.
    if (this.#owed !== job) return;
    this.#owed = null;
    const observers = [...this.#pending];
    this.#pending.clear();
    this.#realm.task(() => {
      const { maxMutationDeliveryChain } = this.#realm.budget;
      if (this.#chain >= maxMutationDeliveryChain) {
        this.#chain = 0;
        for (const observer of observers) this.release(observer);
        this.#realm.deliver(new DomBudgetError("maxMutationDeliveryChain", maxMutationDeliveryChain));
        return;
      }
      for (const observer of observers) {
        const records = this.release(observer);
        if (records.length === 0) continue; // taken, or disconnected
        try {
          notify(observer, records);
        } catch (error) {
          this.#realm.deliver(error);
        }
      }
      // Changes made by those callbacks ask for another turn.
      this.#chain = this.#owed === null ? 0 : this.#chain + 1;
    });
  }

  /** Empty an observer's queue and give back what it cost. */
  release(observer: MutationObserver): MutationRecord[] {
    return queueOf(observer)
      .splice(0)
      .map(({ record, units, bytes }) => {
        this.#units -= units;
        this.#bytes -= bytes;
        return record;
      });
  }

  /** Count one more observed pair, or refuse. */
  admit(): void {
    const { maxMutationObservers } = this.#realm.budget;
    if (this.#watched >= maxMutationObservers) {
      throw new DomBudgetError("maxMutationObservers", maxMutationObservers);
    }
    this.#watched++;
  }

  /** Forget a disconnected observer's `pairs`. */
  dismiss(observer: MutationObserver, pairs: number): void {
    this.release(observer);
    this.#pending.delete(observer);
    this.#watched -= pairs;
  }
}

/** A dictionary member, if it is the object's own (CWE-1321). */
const own = (options: object, name: keyof MutationObserverInit): unknown =>
  Object.hasOwn(options, name) ? (options as Record<string, unknown>)[name] : undefined;

/** The standard's rules for `observe`'s dictionary, each member read once. */
function readOptions(given: unknown, realm: Realm): Options {
  if (typeof given !== "object" || given === null) throw new TypeError("observe: options must be an object");
  const filter = own(given, "attributeFilter");
  let names: Set<string> | null = null;
  if (filter !== undefined) {
    const { maxAttributesPerElement } = realm.budget;
    if (!Array.isArray(filter)) throw new TypeError("observe: attributeFilter must be an array");
    const { length } = filter;
    if (length > maxAttributesPerElement) {
      throw new DomBudgetError("maxAttributesPerElement", maxAttributesPerElement);
    }
    names = new Set();
    for (let i = 0; i < length; i++) {
      const name = `${filter[i]}`;
      withinBytes(name, realm.budget, "maxNameBytes");
      names.add(name);
    }
  }
  const attributeOld = own(given, "attributeOldValue");
  const dataOld = own(given, "characterDataOldValue");
  let attributes = own(given, "attributes");
  let characterData = own(given, "characterData");
  if (attributes === undefined && (attributeOld !== undefined || names !== null)) attributes = true;
  if (characterData === undefined && dataOld !== undefined) characterData = true;
  const options: Options = Object.freeze({
    childList: Boolean(own(given, "childList")),
    attributes: Boolean(attributes),
    characterData: Boolean(characterData),
    subtree: Boolean(own(given, "subtree")),
    attributeOldValue: Boolean(attributeOld),
    characterDataOldValue: Boolean(dataOld),
    attributeFilter: names,
  });
  if (
    !(options.childList || options.attributes || options.characterData) ||
    (!options.attributes && (options.attributeOldValue || names !== null)) ||
    (!options.characterData && options.characterDataOldValue)
  ) {
    throw new TypeError("observe: the options ask for nothing, or contradict each other");
  }
  return options;
}

export class MutationObserver {
  readonly #callback: MutationCallback;
  /** Set by the first `observe`; the class belongs to no environment. */
  #hub: MutationHub | null = null;
  readonly #targets = new Set<Node>();
  readonly #queue: Entry[] = [];

  static {
    queueOf = (observer) => observer.#queue;
    notify = (observer, records) => {
      Reflect.apply(observer.#callback, observer, [records, observer]);
    };
  }

  constructor(callback: MutationCallback) {
    if (typeof callback !== "function") throw new TypeError("MutationObserver: callback must be a function");
    this.#callback = callback;
  }

  observe(target: Node, options?: MutationObserverInit): void {
    this.#callback; // brand
    if (typeof target !== "object" || target === null || watchersOf(target) === undefined) {
      throw new TypeError("observe: not a dom-env node");
    }
    const realm = realmOf(target);
    realm.refuseWhileMetering();
    if (this.#hub !== null && this.#hub !== realm.mutations) throw new DomError("WrongDocumentError", "observe");
    if (realm.scheduler === null) throw new DomRefusedError("an observer without an injected scheduler");
    const read = readOptions(options, realm);
    const others = (watchersOf(target) ?? []).filter((watcher) => watcher.observer !== this);
    if (!this.#targets.has(target)) realm.mutations.admit();
    this.#hub = realm.mutations;
    this.#targets.add(target);
    setWatchers(target, [...others, Object.freeze({ observer: this, options: read })]);
  }

  disconnect(): void {
    const hub = this.#hub;
    if (hub === null) return;
    for (const target of this.#targets) {
      realmOf(target).refuseWhileMetering();
      const others = watchersOf(target)!.filter((watcher) => watcher.observer !== this);
      setWatchers(target, others.length === 0 ? null : others);
    }
    hub.dismiss(this, this.#targets.size);
    this.#targets.clear();
  }

  takeRecords(): MutationRecord[] {
    // Reading the queue proves the receiver even before any `observe`.
    const waiting = this.#queue.length;
    return waiting === 0 || this.#hub === null ? [] : this.#hub.release(this);
  }
}

for (const helper of [staticList, own, readOptions]) Object.freeze(helper);
for (const exported of [MutationHub, MutationObserver]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
