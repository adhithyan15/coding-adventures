/**
 * # Dispatch
 *
 * The path is read from the tree **once**, before any listener runs, and the
 * event travels that copy. A listener may move or remove any node on it, and
 * the journey does not change (CWE-367).
 *
 * ```text
 *   window        capture ──►  │  ▲  ──► bubble (only if `bubbles`)
 *     document                 │  │
 *       html                   │  │
 *         body                 ▼  │
 *           button   target: capture listeners, then bubble listeners
 * ```
 *
 * No step recurses: the path is an array. A listener may dispatch again, which
 * does nest, so the number of dispatches on the stack is budgeted (CWE-674,
 * CWE-835).
 *
 * Depth alone is not enough: a listener that dispatches twice at each of 64
 * levels asks for 2^64 dispatches (CWE-400). So one **task**, meaning an
 * outermost dispatch with everything nested in it and its default actions, may
 * make only `maxDispatchesPerTask`.
 *
 * ```text
 *   click (task begins, 1)
 *     listener ──► dispatch (2) ──► dispatch (3)
 *     default action: input (4), change (5)
 *   (task ends; the next outermost dispatch counts from 1 again)
 * ```
 */
import { DomBudgetError, DomError } from "./errors.js";
import { stateOf } from "./events.js";
import { Node, parentOf } from "./node.js";
import { faceOf, invoke, realmIfTarget } from "./target.js";
import type { activationFinder } from "./activation.js";
import type { Event, EventState } from "./events.js";
import type { Realm } from "./realm.js";
import type { EventTarget } from "./target.js";

/**
 * Refuse, before anything changes, a dispatch that would nest too deep or be
 * one too many for the task under way.
 */
export function roomToDispatch(realm: Realm): void {
  const { maxDispatchDepth, maxDispatchesPerTask } = realm.budget;
  if (realm.depth >= maxDispatchDepth) throw new DomBudgetError("maxDispatchDepth", maxDispatchDepth);
  if (realm.running > 0 && realm.dispatched >= maxDispatchesPerTask) {
    throw new DomBudgetError("maxDispatchesPerTask", maxDispatchesPerTask);
  }
}

/**
 * Target first, then its ancestors, then the window if the walk ended at the
 * document. As the HTML standard says, `load` stops at the document.
 */
function pathOf(windowTarget: EventTarget, target: EventTarget, type: string): EventTarget[] {
  const path: EventTarget[] = [target];
  if (!(target instanceof Node)) return path;
  let at: Node = target;
  for (let parent = parentOf(at); parent !== null; parent = parentOf(at)) path.push((at = parent));
  if (at.nodeType === 9 && type !== "load") path.push(windowTarget);
  return path;
}

/** Is this an event this environment may dispatch now? */
function accept(realm: Realm, event: unknown): EventState {
  const state = stateOf(event);
  if (state === null) throw new TypeError("dispatchEvent: not a dom-env event");
  if (state.dispatching) throw new DomError("InvalidStateError", "dispatchEvent");
  for (const owner of [state.realm, ...state.others.map(realmIfTarget)]) {
    if (owner !== null && owner !== realm) throw new DomError("WrongDocumentError", "dispatchEvent");
  }
  return state;
}

export function dispatch(
  realm: Realm,
  windowTarget: EventTarget,
  activationFor: ReturnType<typeof activationFinder>,
  target: EventTarget,
  event: unknown,
): boolean {
  realm.refuseWhileMetering();
  const state = accept(realm, event);
  roomToDispatch(realm);
  const path = pathOf(windowTarget, target, state.type);
  realm.work(path.length);
  const activation = state.mouse && state.type === "click" ? activationFor(realm, path, state.bubbles) : null;

  if (realm.running === 0) realm.dispatched = 0;
  realm.dispatched++;
  // Held across the default action too, so that what it dispatches is counted.
  realm.running++;
  try {
    state.realm = realm;
    if (state.timeStamp === 0) state.timeStamp = ++realm.sequence;
    state.dispatching = true;
    state.target = faceOf(target);
    state.path = path.map(faceOf);
    realm.depth++;
    let delivered = false;
    try {
      // A checkbox is toggled before its listeners see it.
      activation?.before();
      for (let i = path.length - 1; i >= 0; i--) {
        state.phase = i === 0 ? 2 : 1;
        invoke(path[i], event as Event, state, true);
      }
      for (let i = 0; i < path.length && (i === 0 || state.bubbles); i++) {
        state.phase = i === 0 ? 2 : 3;
        invoke(path[i], event as Event, state, false);
      }
      delivered = true;
    } finally {
      realm.depth--;
      state.dispatching = false;
      state.phase = 0;
      state.currentTarget = null;
      state.path = [];
      state.stop = false;
      state.immediate = false;
      // Undone when cancelled, and when the meter stopped the dispatch.
      if (!delivered || state.canceled) activation?.cancelled();
    }
    if (!state.canceled) activation?.activate();
    return !state.canceled;
  } finally {
    realm.running--;
  }
}

for (const exported of [roomToDispatch, pathOf, accept, dispatch]) Object.freeze(exported);
