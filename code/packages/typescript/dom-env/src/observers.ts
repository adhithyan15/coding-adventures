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
 * | `maxMutationObservers` | observed (observer, node) pairs on one tree, which changes look at | 407, 770 |
 * | `maxMutationRecords` | waiting records, the nodes they list, and all below a removed one | 400, 770 |
 * | `maxMutationRecordBytes` | old values and removed subtrees' bytes those records keep | 400, 770 |
 * | `maxNodesWhileRecordsWait`, `maxBytesWhileRecordsWait` | what is made while records wait | 400, 770 |
 * | `maxObservedTargets` | nodes one observer holds | 400, 770 |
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
import { following, NodeList, parentOf, rootOf, setWatchers, watchedIn, watchersOf, weightOf } from "./node.js";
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
  /** The hub's when this was made; an older one has been reset away. */
  readonly epoch: number;
}

/** A queued record, with what it costs against the limits. */
interface Entry {
  readonly record: MutationRecord;
  readonly units: number;
  readonly bytes: number;
  readonly epoch: number;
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
  /** Has anything been observed since the last reset? */
  #observing = false;
  /** Bumped by a reset. */
  #epoch = 0;
  /** Records queued so far, ever. */
  #recorded = 0;
  /** Observers whose callbacks caused records during the chain under way. */
  readonly #looping = new Set<MutationObserver>();
  /** What the queued records cost. */
  #units = 0;
  #bytes = 0;
  /** Nodes and bytes made since records began to wait (see {@link allocate}). */
  #madeNodes = 0;
  #madeBytes = 0;
  /** True inside {@link passing}. */
  #passing = false;
  /** True while callbacks are being run. */
  #delivering = false;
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
    if (!this.#observing || this.#passing) return;
    const { maxMutationRecords, maxMutationRecordBytes } = this.#realm.budget;
    const full: "maxMutationRecords" | "maxMutationRecordBytes" | null =
      this.#units >= maxMutationRecords
        ? "maxMutationRecords"
        : this.#bytes > maxMutationRecordBytes
          ? "maxMutationRecordBytes"
          : null;
    if (full === null) return;
    for (let at: Node | null = node; at !== null; at = parentOf(at)) {
      if (watchersOf(at)?.some((watcher) => watcher.epoch === this.#epoch)) {
        throw new DomBudgetError(full, this.#realm.budget[full]);
      }
    }
  }

  childList(target: Node, added: readonly Node[], removed: readonly Node[], previous: Node | null, next: Node | null): void {
    if (!this.#observing || added.length + removed.length === 0) return;
    this.#record({ type: "childList", target, added, removed, previous, next, name: null, old: null });
  }

  attributes(target: Node, name: string, old: string | null): void {
    if (!this.#observing) return;
    this.#record({ type: "attributes", target, added: [], removed: [], previous: null, next: null, name, old });
  }

  characterData(target: Node, old: string): void {
    if (!this.#observing) return;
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
        for (const { observer, options, epoch } of watchersOf(at) ?? []) {
          visited++;
          if (epoch !== this.#epoch) continue;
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
      // What a record costs, worked out once. A removed subtree is kept alive
      // by its record, so all of it counts.
      const { maxMutationRecordBytes } = this.#realm.budget;
      let units = 1 + change.added.length;
      let kept = 0;
      for (const node of change.removed) {
        const weight = weightOf(node);
        units += weight.nodes;
        kept += weight.bytes;
      }
      const old = change.old === null ? 0 : utf8LengthUpTo(change.old, maxMutationRecordBytes);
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
        const bytes = oldValue === null ? kept : kept + old;
        this.#units += units;
        this.#bytes += bytes;
        queueOf(observer).push({ record, units, bytes, epoch: this.#epoch });
        this.#pending.add(observer);
        this.#recorded++;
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
      // The change stands, and is finished before anyone is told: the reporter
      // is the caller's code too. The next change asks again.
      this.#realm.defer(error);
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
      // A chain too long stops the observers that have been feeding it, and
      // only them. Past twice that, as when each turn brings a new observer,
      // it stops everyone.
      const long = this.#chain >= maxMutationDeliveryChain;
      const endless = this.#chain >= 2 * maxMutationDeliveryChain;
      let dropped = false;
      this.#delivering = true;
      for (const observer of observers) {
        const records = this.release(observer);
        if (records.length === 0) continue; // taken, disconnected or reset
        if (endless || (long && this.#looping.has(observer))) {
          dropped = true;
          continue;
        }
        const before = this.#recorded;
        try {
          notify(observer, records);
        } catch (error) {
          this.#realm.deliver(error);
        }
        if (this.#recorded !== before) this.#looping.add(observer);
      }
      this.#delivering = false;
      if (dropped) {
        this.#realm.deliver(new DomBudgetError("maxMutationDeliveryChain", maxMutationDeliveryChain));
      }
      // Changes made by those callbacks ask for another turn.
      if (this.#owed === null) {
        this.#chain = 0;
        this.#looping.clear();
      } else this.#chain++;
    });
  }

  /**
   * Count what is made while records wait, before it is made.
   *
   * A record keeps alive every tree it points into, through `target`, a
   * sibling or a removed node, and such a tree can be grown after it was
   * measured. Rather than follow each one, this bounds all of it: what the
   * waiting records keep is at most what existed when the first of them was
   * queued, plus what is made here afterwards, which is limited (CWE-770).
   * Strings and nodes are what is counted; expandos a caller hangs on a node
   * are not.
   */
  allocate(nodes: number, bytes: number): void {
    if (this.#units === 0 || this.#passing) return;
    const { maxNodesWhileRecordsWait, maxBytesWhileRecordsWait } = this.#realm.budget;
    if (this.#madeNodes + nodes > maxNodesWhileRecordsWait) {
      throw new DomBudgetError("maxNodesWhileRecordsWait", maxNodesWhileRecordsWait);
    }
    if (this.#madeBytes + bytes > maxBytesWhileRecordsWait) {
      throw new DomBudgetError("maxBytesWhileRecordsWait", maxBytesWhileRecordsWait);
    }
    this.#madeNodes += nodes;
    this.#madeBytes += bytes;
  }

  /**
   * Run the second half of a change already admitted, which refusing would
   * leave half done: a value moving from a control into its attribute. It is
   * not held to the queue limits or counted as made, so one change may pass
   * the limits by what it records, as any change may.
   */
  passing(job: () => void): void {
    const was = this.#passing;
    this.#passing = true;
    try {
      job();
    } finally {
      this.#passing = was;
    }
  }

  /** Take the watchers a reset left behind off `root` and all below it. */
  prune(root: Node): void {
    let visited = 0;
    for (let node: Node | null = root; node !== null; node = following(node, root)) {
      visited++;
      const watchers = watchersOf(node);
      if (watchers === null || watchers === undefined) continue;
      const live = watchers.filter((watcher) => watcher.epoch === this.#epoch);
      if (live.length < watchers.length) setWatchers(node, live.length === 0 ? null : live);
    }
    this.#realm.work(visited);
  }

  /** Empty an observer's queue and give back what it cost. */
  release(observer: MutationObserver): MutationRecord[] {
    const records: MutationRecord[] = [];
    for (const { record, units, bytes, epoch } of queueOf(observer).splice(0)) {
      if (epoch !== this.#epoch) continue; // reset has written it off
      this.#units -= units;
      this.#bytes -= bytes;
      records.push(record);
    }
    // Nothing waits, so nothing is kept alive.
    if (this.#units === 0) this.#madeNodes = this.#madeBytes = 0;
    return records;
  }

  /**
   * Make `watcher` for a new or renewed observation of `target`. The count of
   * observed pairs is of one tree, as `maxListeners` is, so a tree that is
   * dropped takes its observations with it.
   */
  admit(target: Node, observer: MutationObserver, options: Options): void {
    const { maxMutationObservers } = this.#realm.budget;
    // Those from before a reset are not observations, and are not counted.
    const live = (): readonly Watcher[] => (watchersOf(target) ?? []).filter((watcher) => watcher.epoch === this.#epoch);
    const renewed = live().some((watcher) => watcher.observer === observer);
    if (!renewed && watchedIn(target) >= maxMutationObservers) {
      this.prune(rootOf(target));
      if (watchedIn(target) >= maxMutationObservers) {
        throw new DomBudgetError("maxMutationObservers", maxMutationObservers);
      }
    }
    const others = live().filter((watcher) => watcher.observer !== observer);
    this.#observing = true;
    setWatchers(target, [...others, Object.freeze({ observer, options, epoch: this.#epoch })]);
  }

  get epoch(): number {
    return this.#epoch;
  }

  /** Forget a disconnected observer. */
  dismiss(observer: MutationObserver): void {
    this.release(observer);
    this.#pending.delete(observer);
    this.#looping.delete(observer);
  }

  /**
   * Forget every observation, record and owed delivery. Observers of `root`'s
   * tree are taken off it; any left on a detached tree are written off.
   */
  reset(root: Node): void {
    for (let node: Node | null = root; node !== null; node = following(node, root)) {
      if (watchersOf(node) !== null) setWatchers(node, null);
    }
    for (const observer of this.#pending) queueOf(observer).length = 0;
    this.#pending.clear();
    // A callback may reset: its chain is still being counted, or a callback
    // could reset for ever and never reach the limit.
    if (!this.#delivering) {
      this.#chain = 0;
      this.#looping.clear();
    }
    this.#epoch++;
    this.#observing = false;
    this.#owed = null;
    this.#units = this.#bytes = this.#madeNodes = this.#madeBytes = 0;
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
  /** The hub's epoch when the targets were observed. */
  #epoch = 0;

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
    // Since a reset, what was observed before it is gone.
    if (this.#hub !== null && this.#epoch !== this.#hub.epoch) this.#forget();
    const { maxObservedTargets } = realm.budget;
    if (!this.#targets.has(target) && this.#targets.size >= maxObservedTargets) {
      throw new DomBudgetError("maxObservedTargets", maxObservedTargets);
    }
    realm.mutations.admit(target, this, read);
    this.#hub = realm.mutations;
    this.#epoch = realm.mutations.epoch;
    this.#targets.add(target);
  }

  disconnect(): void {
    const hub = this.#hub;
    if (hub === null) return;
    for (const target of this.#targets) realmOf(target).refuseWhileMetering();
    this.#forget();
    hub.dismiss(this);
  }

  /** Come off every node observed. */
  #forget(): void {
    for (const target of this.#targets) {
      const others = (watchersOf(target) ?? []).filter((watcher) => watcher.observer !== this);
      setWatchers(target, others.length === 0 ? null : others);
    }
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
