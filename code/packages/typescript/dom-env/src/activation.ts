/**
 * # Default actions (BR05 §5.4)
 *
 * A `click` `MouseEvent` has one activation target: the first element on its
 * path that a browser would activate.
 *
 * | target | before listeners | if not cancelled |
 * |---|---|---|
 * | checkbox | toggle | `input`, `change` |
 * | radio | check, uncheck its group | `input`, `change` |
 * | submit button | | `submit` at its form |
 * | reset button | | `reset` at its form, then restore |
 * | `label` | | `click` on its control |
 * | a disabled control, `a[href]`, other controls | | nothing |
 *
 * **Nothing navigates and nothing is fetched** (CWE-918): no action reads
 * `href`, `action` or `formaction`. A key event has no default action, because
 * a synthetic one has none in a browser either.
 *
 * Room for `input` and `change` is taken before the box is toggled, so a
 * budget refuses the click whole: never a box that changed and told no one.
 *
 * Every test here reads private state, never a public getter, which an
 * instance could shadow (CWE-693).
 */
import { checkedness, isInput } from "./controls.js";
import type { Checkedness, HTMLInputElement } from "./controls.js";
import { attributeOf, isHTML, localNameOf } from "./element.js";
import type { Element } from "./element.js";
import { Event, MouseEvent, SubmitEvent } from "./events.js";
import {
  check,
  CONTROLS,
  firstLabelable,
  formOwner,
  isDisabled,
  isLabelable,
  restoreDefaults,
  rivals,
  sameGroup,
  settleRadios,
  typeOf,
  uncheck,
} from "./forms.js";
import { following, parentOf, rootOf } from "./node.js";
import type { Node } from "./node.js";
import type { Realm } from "./realm.js";
import type { EventTarget } from "./target.js";

/** What a click on an element does. */
export interface Activation {
  before(): void;
  cancelled(): void;
  activate(): void;
}

const nothing = (): void => {};
const INERT: Activation = Object.freeze({ before: nothing, cancelled: nothing, activate: nothing });

/** Dispatch one of dom-env's own events. */
function fire(realm: Realm, target: EventTarget, event: Event, reserved = false): boolean {
  return realm.behaviour.dispatch(realm, target, event, reserved);
}

function toggle(realm: Realm, input: HTMLInputElement, radio: boolean): Activation {
  // Unset if `before` never got as far as changing anything.
  let was: Checkedness | undefined;
  let others: [HTMLInputElement, Checkedness][] = [];
  realm.take(2); // `input` and `change`
  return {
    before() {
      others = (radio ? rivals(realm, input) : []).map((other) => [other, checkedness(other)]);
      was = checkedness(input);
      for (const [other] of others) uncheck(realm, other);
      check(realm, input, { checked: radio || !was.checked, dirty: true });
    },
    cancelled() {
      const before = was;
      if (before === undefined) return;
      realm.finishing(() => {
        check(realm, input, before);
        // Give back what was checked, if it is still of this group; listeners
        // may have moved it, or checked another, which then gives way.
        const back = others.filter(([other]) => sameGroup(realm, input, other));
        for (const [other, state] of back) check(realm, other, state);
        const winner = back.length > 0 ? back[0][0] : input;
        if (checkedness(winner).checked) settleRadios(realm, [winner]);
      });
    },
    activate() {
      if (rootOf(input).nodeType !== 9) return;
      fire(realm, input, new Event("input", { bubbles: true, composed: true }), true);
      fire(realm, input, new Event("change", { bubbles: true }), true);
    },
  };
}

/** Forms whose `submit` or `reset` is being delivered: no re-entry. */
type Busy = WeakMap<Element, Set<string>>;

/** Run `work` unless this form is already doing `kind`, as browsers do. */
function once(busy: Busy, form: Element, kind: string, work: () => void): void {
  const kinds = busy.get(form) ?? new Set<string>();
  if (kinds.has(kind)) return;
  busy.set(form, kinds.add(kind));
  try {
    work();
  } finally {
    kinds.delete(kind);
  }
}

/**
 * The form actions of one environment. The re-entry marks live here, in the
 * closure, so that the module keeps no state of its own.
 */
export function formActions(): {
  submit(realm: Realm, form: Element, submitter: Element): void;
  reset(realm: Realm, form: Element): void;
} {
  const busy: Busy = new WeakMap();
  return Object.freeze({
    submit(realm: Realm, form: Element, submitter: Element): void {
      // A form that is not in the document cannot be submitted.
      if (rootOf(form).nodeType !== 9) return;
      once(busy, form, "submit", () => {
        fire(realm, form, new SubmitEvent("submit", { bubbles: true, cancelable: true, submitter }));
      });
    },
    reset(realm: Realm, form: Element): void {
      realm.refuseWhileMetering();
      realm.task(() => once(busy, form, "reset", () => {
        realm.take(1);
        if (!fire(realm, form, new Event("reset", { bubbles: true, cancelable: true }), true)) return;
        // The `reset` event is already out: finish what it announced.
        restoreDefaults(realm, form);
      }));
    },
  });
}

/** The first control `label` names: by `for`, or the first one inside it. */
function labelled(realm: Realm, label: Element): Element | null {
  const wanted = attributeOf(label, "for");
  if (wanted === null) return firstLabelable(realm, label);
  if (wanted === "") return null;
  const root = rootOf(label);
  let visited = 0;
  let node = following(root, root);
  for (; node !== null; node = following(node, root)) {
    visited++;
    if (node.nodeType === 1 && attributeOf(node as Element, "id") === wanted) break;
  }
  realm.work(visited);
  return node !== null && isLabelable(node as Element) ? (node as Element) : null;
}

function inside(node: EventTarget, ancestor: Element): boolean {
  for (let at: Node | null = node as Node; at !== null; at = parentOf(at)) {
    if (at === ancestor) return true;
  }
  return false;
}

function clickControl(realm: Realm, label: Element, target: EventTarget): Activation {
  return {
    ...INERT,
    activate() {
      const control = labelled(realm, label);
      // A click from inside the control (a label within its own control) is not
      // sent back to it.
      if (control === null || inside(target, control) || isDisabled(control)) return;
      fire(realm, control, new MouseEvent("click", { bubbles: true, cancelable: true, composed: true }));
    },
  };
}

/** What activating `element` does, or `null` if it is not activatable. */
function behaviourOf(realm: Realm, forms: ReturnType<typeof formActions>, element: Element, target: EventTarget): Activation | null {
  const name = localNameOf(element)!; // the finder passes HTML elements only
  if (name === "label") return clickControl(realm, element, target);
  if (name === "a") return attributeOf(element, "href") === null ? null : INERT;
  if (!CONTROLS.has(name)) return null;
  if (isDisabled(element) || name === "select" || name === "textarea") return INERT;
  const type = typeOf(element);
  if (isInput(element) && (type === "checkbox" || type === "radio")) return toggle(realm, element, type === "radio");
  return { ...INERT, activate: () => press(realm, forms, element) };
}

/**
 * HTML's `click()`: a synthetic click, which has the default actions of any
 * other. A disabled control ignores it, and an element already being clicked
 * is not clicked again.
 */
export function clicker(): (realm: Realm, element: Element) => void {
  const busy = new WeakSet<Element>();
  return Object.freeze((realm: Realm, element: Element): void => {
    realm.refuseWhileMetering();
    if (busy.has(element) || isDisabled(element)) return;
    busy.add(element);
    try {
      const init = { bubbles: true, cancelable: true, composed: true, view: realm.window };
      fire(realm, element, new MouseEvent("click", init));
    } finally {
      busy.delete(element);
    }
  });
}

/**
 * A button's action is read **after** its click listeners, as in a browser: a
 * listener may change its `type`, disable it or move it out of the form.
 */
function press(realm: Realm, forms: ReturnType<typeof formActions>, button: Element): void {
  if (isDisabled(button)) return;
  const type = typeOf(button);
  const resets = type === "reset";
  // A button submits unless it says otherwise; an input only if it says so.
  const submits =
    localNameOf(button) === "button" ? !resets && type !== "button" : type === "submit" || type === "image";
  const form = resets || submits ? formOwner(realm, button) : null;
  if (form === null) return;
  if (resets) forms.reset(realm, form);
  else forms.submit(realm, form, button);
}

/** Built once per environment; finds the activation target of a click. */
export function activationFinder(
  forms: ReturnType<typeof formActions>,
): (realm: Realm, path: readonly EventTarget[], bubbles: boolean) => Activation | null {
  return Object.freeze((realm: Realm, path: readonly EventTarget[], bubbles: boolean): Activation | null => {
    for (let i = 0; i < path.length && (i === 0 || bubbles); i++) {
      const node = path[i] as Node;
      if (!isHTML(node)) continue;
      const found = behaviourOf(realm, forms, node as Element, path[0]);
      if (found !== null) return found;
    }
    return null;
  });
}

for (const exported of [fire, toggle, once, formActions, labelled, inside, clickControl, behaviourOf, clicker, press, activationFinder, nothing]) {
  Object.freeze(exported);
}
