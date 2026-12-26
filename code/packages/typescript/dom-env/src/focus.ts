/**
 * # Focus
 *
 * One element per document may be focused. Moving focus tells both sides, in
 * this order, as browsers do:
 *
 * ```text
 *   focus(b) while a has focus:
 *     blur(a)  focusout(a)   relatedTarget = b     activeElement is <body>
 *     focus(b) focusin(b)    relatedTarget = a     activeElement is b
 * ```
 *
 * `blur` and `focus` do not bubble; `focusout` and `focusin` do. Any of the
 * four listeners may move focus again, so after each event the change checks
 * that nothing has overtaken it.
 *
 * Room for all of the change's events is taken before anything moves, so a
 * budget refuses the whole change and never leaves half of it. (The injected
 * meter may still throw part way.)
 */
import { attributeOf, localNameOf } from "./element.js";
import type { Element } from "./element.js";
import { FocusEvent } from "./events.js";
import { isDisabled, typeOf } from "./forms.js";
import { parseInteger } from "./names.js";
import { rootOf } from "./node.js";
import type { Realm } from "./realm.js";

/** Focusable without a `tabindex`. */
function focusableByNature(element: Element): boolean {
  switch (localNameOf(element)) {
    case "a":
      return attributeOf(element, "href") !== null;
    case "input":
      return typeOf(element) !== "hidden";
    case "button":
    case "select":
    case "textarea":
    case "iframe":
      return true;
    default:
      return false;
  }
}

export function tabIndexOf(element: Element): number {
  return parseInteger(attributeOf(element, "tabindex") ?? "") ?? (focusableByNature(element) ? 0 : -1);
}

function isFocusable(element: Element, mustFinish = false): boolean {
  if (rootOf(element).nodeType !== 9 || isDisabled(element, mustFinish)) return false;
  if (parseInteger(attributeOf(element, "tabindex") ?? "") !== null) return true;
  const editable = attributeOf(element, "contenteditable");
  return focusableByNature(element) || (editable !== null && editable !== "false");
}

function fire(realm: Realm, target: Element, type: string, bubbles: boolean, relatedTarget: Element | null): void {
  const event = new FocusEvent(type, { bubbles, composed: true, relatedTarget, view: realm.window });
  realm.behaviour.dispatch(realm, target, event, true);
}

/**
 * Give up `old`'s focus. Returns false if one of its listeners moved focus, in
 * which case the caller's change has been overtaken and stops.
 */
function release(realm: Realm, old: Element, next: Element | null): boolean {
  realm.focused = null;
  const turn = ++realm.focusChanges;
  fire(realm, old, "blur", false, next);
  if (turn !== realm.focusChanges) return false;
  fire(realm, old, "focusout", true, next);
  return turn === realm.focusChanges;
}

export function focus(realm: Realm, element: Element): void {
  realm.refuseWhileMetering();
  realm.task(() => {
    if (realm.focused === element || !isFocusable(element)) return;
    const old = realm.focused;
    // blur and focusout, then focus and focusin.
    realm.take(old === null ? 2 : 4);
    if (old !== null && !release(realm, old, element)) return;
    // A blur listener may have removed or disabled the new element.
    if (!isFocusable(element, true)) return;
    realm.focused = element;
    const turn = ++realm.focusChanges;
    fire(realm, element, "focus", false, old);
    if (turn === realm.focusChanges) fire(realm, element, "focusin", true, old);
  });
}

export function blur(realm: Realm, element: Element): void {
  realm.refuseWhileMetering();
  realm.task(() => {
    if (realm.focused !== element) return;
    realm.take(2);
    release(realm, element, null);
  });
}

for (const exported of [focusableByNature, tabIndexOf, isFocusable, fire, release, focus, blur]) {
  Object.freeze(exported);
}
