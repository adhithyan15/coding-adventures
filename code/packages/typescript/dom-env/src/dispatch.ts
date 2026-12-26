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
 * levels asks for 2^64 dispatches (CWE-400). So one **task** (see
 * `realm.ts`) may make only `maxDispatchesPerTask`, and do only so much work.
 *
 * ```text
 *   click (task begins, 1)
 *     listener ──► dispatch (2) ──► dispatch (3)
 *     default action: input (4), change (5)
 *   (task ends; the next outermost dispatch counts from 1 again)
 * ```
 */
import { DomError } from "./errors.js";
import { stateOf } from "./events.js";
import { Node, parentOf } from "./node.js";
import { attachCause } from "./realm.js";
import { faceOf, invoke, realmIfTarget } from "./target.js";
import type { activationFinder } from "./activation.js";
import type { Event, EventState } from "./events.js";
import type { Realm } from "./realm.js";
import type { EventTarget } from "./target.js";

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
  reserved = false,
): boolean {
  realm.refuseWhileMetering();
  const state = accept(realm, event);
  // The task is held across the default action too, to count what it does.
  return realm.task(() => {
    if (!reserved) realm.take(1);
    const path = pathOf(windowTarget, target, state.type);
    realm.work(path.length, reserved);
    const activation = state.mouse && state.type === "click" ? activationFor(realm, path, state.bubbles) : null;

    state.realm = realm;
    state.reserved = reserved;
    if (state.timeStamp === 0) state.timeStamp = ++realm.sequence;
    state.dispatching = true;
    state.target = faceOf(target);
    state.path = path.map(faceOf);
    realm.depth++;
    let delivered = false;
    let failed: { error: unknown } | null = null;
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
    } catch (error) {
      failed = { error };
      throw error;
    } finally {
      realm.depth--;
      state.dispatching = false;
      state.phase = 0;
      state.currentTarget = null;
      state.path = [];
      state.stop = false;
      state.immediate = false;
      // Undone when cancelled, and when the meter or a budget stopped the dispatch.
      if (!delivered || state.canceled) {
        try {
          activation?.cancelled();
        } catch (error) {
          // Never in place of the error already on its way out.
          if (failed === null) throw error;
          attachCause(failed.error, error);
        }
      }
    }
    if (!state.canceled) activation?.activate();
    return !state.canceled;
  });
}

for (const exported of [pathOf, accept, dispatch]) Object.freeze(exported);
