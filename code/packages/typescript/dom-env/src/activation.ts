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
import { attributeOf, checkedState, isHTML, localNameOf, setCheckedState } from "./element.js";
import type { Element } from "./element.js";
import { DomNotImplementedError } from "./errors.js";
import { Event, MouseEvent, SubmitEvent } from "./events.js";
import { following, parentOf, remembered, rootOf } from "./node.js";
import type { Node } from "./node.js";
import { asciiLower } from "./names.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";
import type { EventTarget } from "./target.js";

/** What a click on an element does. */
export interface Activation {
  before(): void;
  cancelled(): void;
  activate(): void;
}

const nothing = (): void => {};
const INERT: Activation = Object.freeze({ before: nothing, cancelled: nothing, activate: nothing });

const CONTROLS: ReadonlySet<string> = new Set(["button", "input", "select", "textarea"]);

/** The `type` of an input or button, ASCII lower case. */
export function typeOf(element: Element): string {
  return asciiLower(attributeOf(element, "type") ?? "");
}

const firstLegend = Object.freeze((fieldset: Node, visit: () => void): Node | null => {
  let child = fieldset.firstChild;
  for (; child !== null && !isHTML(child, "legend"); child = child.nextSibling) visit();
  return child;
});

/**
 * A control is disabled by its own attribute, or by a disabled `fieldset`
 * around it, unless it sits in that fieldset's first `legend`. Which child
 * that is, is remembered until the fieldset's children change. `mustFinish` is
 * passed to {@link Realm.work} by a change already under way.
 */
export function isDisabled(element: Element, mustFinish = false): boolean {
  if (!CONTROLS.has(localNameOf(element) ?? "")) return false;
  if (attributeOf(element, "disabled") !== null) return true;
  let visited = 0;
  let disabled = false;
  let child: Node = element;
  for (let at = parentOf(element); at !== null && !disabled; child = at, at = parentOf(at)) {
    visited++;
    if (!isHTML(at, "fieldset") || attributeOf(at, "disabled") === null) continue;
    disabled = remembered(at, (fieldset) => firstLegend(fieldset, () => visited++)) !== child;
  }
  realmOf(element).work(visited, mustFinish);
  return disabled;
}

/**
 * The nearest `form` ancestor. The `form="id"` attribute belongs to slice 4;
 * meeting it here says so, so that a submit is never silently dropped.
 */
function formOf(element: Element): Element | null {
  if (attributeOf(element, "form") !== null) throw new DomNotImplementedError("the form attribute", 4);
  let visited = 0;
  let at = parentOf(element);
  for (; at !== null && !isHTML(at, "form"); at = parentOf(at)) visited++;
  realmOf(element).work(visited);
  return at as Element | null;
}

/** The other radio buttons that share a tree, a form and a non-empty name. */
function radioGroup(realm: Realm, radio: Element): Element[] {
  const name = attributeOf(radio, "name");
  const group: Element[] = [];
  if (name === null || name === "") return group;
  const form = formOf(radio);
  const root = rootOf(radio);
  let visited = 0;
  for (let node: Node | null = root; node !== null; node = following(node, root)) {
    visited++;
    if (node === radio || !isHTML(node, "input")) continue;
    const other = node as Element;
    if (typeOf(other) === "radio" && attributeOf(other, "name") === name && formOf(other) === form) {
      group.push(other);
    }
  }
  realm.work(visited);
  return group;
}

/** Set checkedness, keeping at most one radio of a group checked. */
export function setChecked(realm: Realm, input: Element, checked: boolean): void {
  realm.refuseWhileMetering();
  const others = checked && typeOf(input) === "radio" ? radioGroup(realm, input) : [];
  for (const other of others) setCheckedState(other, false);
  setCheckedState(input, checked);
}

/** Dispatch one of dom-env's own events. */
function fire(realm: Realm, target: EventTarget, event: Event, reserved = false): boolean {
  return realm.behaviour.dispatch(realm, target, event, reserved);
}

function toggle(realm: Realm, input: Element, radio: boolean): Activation {
  let saved: [Element, boolean | null][] = [];
  realm.take(2); // `input` and `change`
  return {
    before() {
      const group = radio ? radioGroup(realm, input) : [];
      saved = [input, ...group].map((element) => [element, checkedState(element).dirty]);
      for (const other of group) setCheckedState(other, false);
      setCheckedState(input, radio || !checkedState(input).checked);
    },
    cancelled() {
      for (const [element, dirty] of saved) setCheckedState(element, dirty);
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
        if (!fire(realm, form, new Event("reset", { bubbles: true, cancelable: true }))) return;
        const inputs: Element[] = [];
        let visited = 0;
        for (let node = following(form, form); node !== null; node = following(node, form)) {
          visited++;
          if (isHTML(node, "input")) inputs.push(node);
        }
        // The `reset` event is already out: finish what it announced.
        realm.work(visited, true);
        for (const input of inputs) setCheckedState(input, null);
      }));
    },
  });
}

/** The first control `label` names: by `for`, or the first one inside it. */
function labelled(realm: Realm, label: Element): Element | null {
  const wanted = attributeOf(label, "for");
  const root = wanted === null ? label : rootOf(label);
  let visited = 0;
  let found: Element | null = null;
  for (let node = following(root, root); node !== null && found === null; node = following(node, root)) {
    visited++;
    const name = localNameOf(node);
    if (name === null) continue;
    const element = node as Element;
    const matches = wanted === null || (wanted !== "" && attributeOf(element, "id") === wanted);
    if (!matches) continue;
    const control = CONTROLS.has(name) && !(name === "input" && typeOf(element) === "hidden");
    if (control) found = element;
    else if (wanted !== null) break; // the id names something else
  }
  realm.work(visited);
  return found;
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
  if (name === "input" && (type === "checkbox" || type === "radio")) return toggle(realm, element, type === "radio");
  return { ...INERT, activate: () => press(realm, forms, element) };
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
  const form = resets || submits ? formOf(button) : null;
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

for (const exported of [typeOf, firstLegend, isDisabled, formOf, radioGroup, setChecked, fire, toggle, once, formActions, labelled, inside, clickControl, behaviourOf, press, activationFinder, nothing]) {
  Object.freeze(exported);
}
