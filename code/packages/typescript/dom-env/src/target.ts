/**
 * # Event targets and their listeners
 *
 * A listener is a function, or an object with `handleEvent`, filed under an
 * event type:
 *
 * ```text
 *   #listeners: Map
 *     "click"  ──► [ {callback, capture:false}, {callback, capture:true, once} ]
 *     "keydown"──► [ {callback, passive} ]
 * ```
 *
 * The same callback with the same `capture` is registered once. The map is a
 * `Map`, so a type such as `__proto__` is only a name (CWE-1321). A string is
 * never a listener, and nothing here turns one into code (CWE-94).
 *
 * `onclick` and its siblings are one more entry in the same list, so they run
 * in the order they were first assigned, as in a browser.
 *
 * ## Bounded
 *
 * A target holds at most `maxListenersPerTarget`, and one tree at most
 * `maxListeners` (CWE-770), counted as `maxNodes` is: a node's listeners move
 * with it, so a tree that is dropped takes its count with it. A removed or
 * `once` listener gives its place back at once. An aborted one gives it back
 * when its type is next added to or dispatched, or when its target or tree
 * would otherwise be full. The window is in no tree and counts its own.
 *
 * Only a listener with a signal can be aborted, so those are counted too, and
 * where there are none there is no sweep. Where there are some, every one has
 * to be asked: nothing tells dom-env that a signal fired, because it never
 * subscribes to the caller's object.
 *
 * A signal is the caller's object. Nothing can be changed while its `aborted`
 * is being read.
 */
import { DomBudgetError } from "./errors.js";
import { cancel } from "./events.js";
import type { Event, EventState } from "./events.js";
import { withinBytes } from "./names.js";
import type { Realm } from "./realm.js";

/**
 * Only this package holds this key, so only it can construct a node or a
 * target (BR05 §2: nodes come from the document's factories, as in a browser).
 */
export const CONSTRUCT: unique symbol = Symbol("dom-env construct");

/** What `addEventListener` takes. */
export type EventListenerValue =
  | ((this: any, event: any) => unknown)
  | { handleEvent(event: any): unknown }
  | null;

/** The part of an `AbortSignal` that dom-env reads. */
export interface AbortState {
  readonly aborted: boolean;
}

export interface ListenerOptions {
  readonly capture?: boolean;
  readonly once?: boolean;
  readonly passive?: boolean;
  readonly signal?: AbortState;
}

interface Listener {
  /** For an `on…` property, the function last assigned to it. */
  callback: object;
  readonly handler: boolean;
  readonly capture: boolean;
  readonly once: boolean;
  readonly passive: boolean;
  readonly signal: AbortState | null;
  removed: boolean;
}

/**
 * Own properties only, each read once (CWE-1321, CWE-367). React's probe for
 * passive support is an own `passive` getter, and it is read even when the
 * callback is `null`.
 */
function readOptions(options: unknown): Pick<Listener, "capture" | "once" | "passive"> & { signal: AbortState | undefined } {
  // `undefined` is "no signal"; anything else is checked by `addEventListener`.
  const read = { capture: false, once: false, passive: false, signal: undefined as AbortState | undefined };
  if (typeof options !== "object" || options === null) {
    read.capture = Boolean(options);
    return read;
  }
  const own = (key: string): unknown =>
    Object.hasOwn(options, key) ? (options as Record<string, unknown>)[key] : undefined;
  read.capture = Boolean(own("capture"));
  read.once = Boolean(own("once"));
  read.passive = Boolean(own("passive"));
  read.signal = own("signal") as AbortState | undefined;
  return read;
}

/**
 * How a target in a tree counts a listener in or out. It throws, before
 * anything changes, if the tree has no room. `signalled` marks a listener that
 * has a signal, which the tree counts apart.
 */
export type Tally = (target: EventTarget, delta: 1 | -1, signalled: boolean) => void;

/** Read a new signal's `aborted`, once, and check that it is one. */
function abortedNow(realm: Realm, signal: unknown): boolean {
  if (typeof signal === "object" && signal !== null) {
    const aborted: unknown = realm.guard(() => (signal as AbortState).aborted);
    if (typeof aborted === "boolean") return aborted;
  }
  throw new TypeError("addEventListener: signal must be an AbortSignal");
}

/** Has a registered listener's signal aborted it? */
function isAborted(realm: Realm, listener: Listener): boolean {
  const { signal } = listener;
  return signal !== null && realm.guard(() => Boolean(signal.aborted));
}

/** The environment a target belongs to, or `null` for anything else. */
export let realmIfTarget: (value: unknown) => Realm | null;
export let realmOf: (target: EventTarget) => Realm;
/** The object events report for a target: itself, or the `window` it stands for. */
export let faceOf: (target: EventTarget) => object;
/** Run one node's listeners for one pass of a dispatch. */
export let invoke: (target: EventTarget, event: Event, state: EventState, capture: boolean) => void;
export let handlerOf: (target: EventTarget, type: string) => object | null;
export let setHandler: (target: EventTarget, type: string, value: unknown) => void;
/** Drop every aborted listener of one target. */
export let sweep: (target: EventTarget) => void;

export class EventTarget {
  readonly #realm: Realm;
  readonly #face: object;
  readonly #tally: Tally | null;
  #listeners: Map<string, Listener[]> | null = null;
  #handlers: Map<string, Listener> | null = null;
  #count = 0;
  /** How many of them have a signal. */
  #signalled = 0;

  static {
    realmIfTarget = (value) =>
      typeof value === "object" && value !== null && #realm in value ? value.#realm : null;
    realmOf = (target) => target.#realm;
    faceOf = (target) => target.#face;

    invoke = (target, event, state, capture) => {
      const list = target.#listeners?.get(state.type);
      if (list === undefined || state.stop) return;
      const realm = target.#realm;
      // The copy is what makes a listener added now wait for the next event.
      realm.work(list.length, state.reserved);
      for (const listener of list.filter((entry) => entry.capture === capture)) {
        if (listener.removed) continue;
        if (isAborted(realm, listener)) {
          target.#drop(state.type, listener);
          continue;
        }
        realm.work(1, state.reserved);
        if (listener.once) target.#drop(state.type, listener);
        state.currentTarget = target.#face;
        state.passive = listener.passive;
        try {
          const { callback } = listener;
          if (typeof callback === "function") {
            const result = Reflect.apply(callback, target.#face, [event]);
            if (listener.handler && result === false) cancel(state);
          } else {
            (callback as { handleEvent(event: Event): unknown }).handleEvent(event);
          }
        } catch (error) {
          // One broken listener does not stop the others, and is not lost.
          realm.deliver(error);
        } finally {
          state.passive = false;
        }
        if (state.immediate) break;
      }
    };

    sweep = (target) => {
      if (target.#signalled === 0) return;
      let checked = 0;
      for (const [type, list] of target.#listeners!) {
        for (const listener of [...list]) {
          checked++;
          if (isAborted(target.#realm, listener)) target.#drop(type, listener);
        }
      }
      target.#realm.work(checked);
    };

    handlerOf = (target, type) => target.#handlers?.get(type)?.callback ?? null;

    setHandler = (target, type, value) => {
      target.#realm.refuseWhileMetering();
      const existing = target.#handlers?.get(type);
      // Anything but a function or an object means "no handler": a string is
      // not compiled.
      if (typeof value !== "function" && (typeof value !== "object" || value === null)) {
        if (existing !== undefined) {
          target.#handlers!.delete(type);
          target.#drop(type, existing);
        }
        return;
      }
      if (existing !== undefined) {
        existing.callback = value;
        return;
      }
      const listener: Listener = {
        callback: value,
        handler: true,
        capture: false,
        once: false,
        passive: false,
        signal: null,
        removed: false,
      };
      target.#store(type, listener);
      (target.#handlers ??= new Map()).set(type, listener);
    };
  }

  constructor(key: typeof CONSTRUCT, realm: Realm, face?: object, tally?: Tally) {
    if (key !== CONSTRUCT) throw new TypeError("Illegal constructor");
    this.#realm = realm;
    this.#face = face ?? this;
    this.#tally = tally ?? null;
  }

  addEventListener(type: string, callback: EventListenerValue, options?: boolean | ListenerOptions): void {
    const realm = this.#realm;
    const name = `${type}`;
    const settings = readOptions(options);
    if (callback === null || callback === undefined) return;
    if (typeof callback !== "function" && typeof callback !== "object") {
      throw new TypeError("addEventListener: the listener must be a function or an object");
    }
    withinBytes(name, realm.budget, "maxNameBytes");
    realm.refuseWhileMetering();
    const { signal: given } = settings;
    if (given !== undefined && abortedNow(realm, given)) return;
    const signal = given ?? null;
    for (const entry of [...(this.#listeners?.get(name) ?? [])]) {
      // The new signal has just been read, and is not read again.
      if (entry.signal !== signal && isAborted(realm, entry)) this.#drop(name, entry);
      else if (!entry.handler && entry.callback === callback && entry.capture === settings.capture) return;
    }
    this.#store(name, { callback, handler: false, ...settings, signal, removed: false });
  }

  removeEventListener(type: string, callback: EventListenerValue, options?: boolean | ListenerOptions): void {
    const name = `${type}`;
    const { capture } = readOptions(options);
    this.#realm.refuseWhileMetering();
    const found = this.#listeners
      ?.get(name)
      ?.find((entry) => !entry.handler && entry.callback === callback && entry.capture === capture);
    if (found !== undefined) this.#drop(name, found);
  }

  /** Returns `false` if the event was cancelled. */
  dispatchEvent(event: Event): boolean {
    return this.#realm.behaviour.dispatch(this.#realm, this, event);
  }

  #store(type: string, listener: Listener): void {
    const realm = this.#realm;
    const { maxListenersPerTarget, maxListeners } = realm.budget;
    if (this.#count >= maxListenersPerTarget) sweep(this);
    if (this.#count >= maxListenersPerTarget) {
      throw new DomBudgetError("maxListenersPerTarget", maxListenersPerTarget);
    }
    if (this.#tally !== null) this.#tally(this, 1, listener.signal !== null);
    else {
      if (this.#count >= maxListeners) sweep(this);
      if (this.#count >= maxListeners) throw new DomBudgetError("maxListeners", maxListeners);
    }
    this.#listeners ??= new Map();
    const list = this.#listeners.get(type);
    if (list === undefined) this.#listeners.set(type, [listener]);
    else list.push(listener);
    this.#count++;
    if (listener.signal !== null) this.#signalled++;
  }

  /** `listener` is in the list for `type`: every caller has just found it there. */
  #drop(type: string, listener: Listener): void {
    const list = this.#listeners!.get(type)!;
    list.splice(list.indexOf(listener), 1);
    if (list.length === 0) this.#listeners!.delete(type);
    listener.removed = true;
    this.#count--;
    if (listener.signal !== null) this.#signalled--;
    this.#tally?.(this, -1, listener.signal !== null);
  }
}

/**
 * `window.EventTarget` for one environment. A standalone target has the same
 * brand as a node and is charged like a tree of one node. Its prototype is the
 * shared one, so nodes are `instanceof` it, and a class may extend it.
 */
export function constructibleEventTarget(realm: Realm): typeof EventTarget {
  const shared = EventTarget;
  const own = function EventTarget(): object {
    if (new.target === undefined) throw new TypeError("EventTarget: use new");
    return Reflect.construct(shared, [CONSTRUCT, realm], new.target) as object;
  };
  own.prototype = shared.prototype;
  Object.freeze(own);
  return own as unknown as typeof EventTarget;
}

for (const helper of [readOptions, abortedNow, isAborted, constructibleEventTarget]) Object.freeze(helper);
Object.freeze(EventTarget.prototype);
Object.freeze(EventTarget);
