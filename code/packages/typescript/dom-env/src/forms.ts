/**
 * # What controls do to each other
 *
 * A control's state is its own (`controls.ts`). This file holds the rules that
 * span several: who owns a control, which radios form a group, which option a
 * select shows, what a reset restores.
 *
 * ## The two invariants
 *
 * | rule | kept when |
 * |---|---|
 * | at most one radio of a group is checked | `checked`, `name`, `type`, `form` change, a radio is inserted, a form resets |
 * | a single-choice select has one selected option | `selected` changes, options are inserted or removed, a reset |
 *
 * A radio group is every radio with the same non-empty name, the same form
 * owner and the same tree. A select remembers its chosen option, so adding or
 * removing one of many costs the same as of few (CWE-407).
 *
 * The walks are work for the meter and the task budget (CWE-400). Those that
 * finish a change already made are counted and never refused; the change is
 * refused beforehand instead, once a task's work is spent.
 */
import {
  checkedness,
  chosenOf,
  forgetValue,
  isInput,
  isOption,
  isSelect,
  isTextArea,
  optionValue,
  retype,
  selectedness,
  setCheckedness,
  setChosen,
  setSelectedness,
} from "./controls.js";
import type { HTMLInputElement, HTMLOptionElement, HTMLSelectElement } from "./controls.js";
import { attributeOf, isHTML, localNameOf } from "./element.js";
import type { Element } from "./element.js";
import { LiveList, makeLive } from "./lists.js";
import { childrenOf, following, markedInputs, Node, NodeList, parentOf, remembered, rootOf, versionOf } from "./node.js";
import { asciiLower } from "./names.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";
import { inputType, parseNumber } from "./values.js";

export const CONTROLS: ReadonlySet<string> = new Set(["button", "input", "select", "textarea"]);

/** The `type` of an input or button, ASCII lower case. */
export function typeOf(element: Element): string {
  return asciiLower(attributeOf(element, "type") ?? "");
}

const firstLegend = Object.freeze((fieldset: Node, visit: () => void): Node | null => {
  for (const child of childrenOf(fieldset)) {
    if (isHTML(child, "legend")) return child;
    visit();
  }
  return null;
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

// ── Form owners ────────────────────────────────────────────────────────────

/** Every element of a tree, in order, and the first to hold each id. */
export function survey(realm: Realm, root: Node): { elements: Element[]; ids: Map<string, Element> } {
  const elements: Element[] = [];
  const ids = new Map<string, Element>();
  let visited = 0;
  for (let node: Node | null = root; node !== null; node = following(node, root)) {
    visited++;
    if (node.nodeType !== 1) continue;
    const element = node as Element;
    elements.push(element);
    const id = attributeOf(element, "id");
    if (id !== null && id !== "" && !ids.has(id)) ids.set(id, element);
  }
  realm.work(visited, true);
  return { elements, ids };
}

/**
 * The form a control belongs to. A `form="id"` attribute on a connected
 * control names it, and nothing else counts; otherwise the nearest ancestor.
 * An option takes its select's. `ids` saves the search for a caller that has
 * surveyed the tree.
 */
export function formOwner(realm: Realm, element: Element, ids?: ReadonlyMap<string, Element>): Element | null {
  if (isOption(element)) {
    const select = ownerSelect(element);
    return select === null ? null : formOwner(realm, select, ids);
  }
  const wanted = attributeOf(element, "form");
  if (wanted !== null) {
    const root = rootOf(element);
    if (root.nodeType === 9) {
      const found = (ids ?? survey(realm, root).ids).get(wanted);
      return found !== undefined && isHTML(found, "form") ? found : null;
    }
  }
  let visited = 0;
  let at = parentOf(element);
  for (; at !== null && !isHTML(at, "form"); at = parentOf(at)) visited++;
  realm.work(visited, true);
  return at as Element | null;
}

// ── Radio groups ───────────────────────────────────────────────────────────

const isRadio = (element: Element): element is HTMLInputElement => isInput(element) && typeOf(element) === "radio";

const uncheck = (radio: HTMLInputElement): void =>
  setCheckedness(radio, { checked: false, dirty: checkedness(radio).dirty });

/** The other radios that share a tree, a form and a non-empty name. */
export function radioGroup(realm: Realm, radio: Element): HTMLInputElement[] {
  const name = attributeOf(radio, "name");
  if (name === null || name === "") return [];
  const { elements, ids } = survey(realm, rootOf(radio));
  const form = formOwner(realm, radio, ids);
  return elements.filter(
    (other): other is HTMLInputElement =>
      other !== radio && isRadio(other) && attributeOf(other, "name") === name && formOwner(realm, other, ids) === form,
  );
}

/**
 * Each of `winners`, all in one tree, has just become checked: uncheck the
 * rest of its group. Of two in one group, the later wins. One walk, however
 * many there are.
 */
function settleRadios(realm: Realm, winners: readonly HTMLInputElement[]): void {
  const named = winners.filter((radio) => (attributeOf(radio, "name") ?? "") !== "");
  if (named.length === 0) return;
  const { elements, ids } = survey(realm, rootOf(named[0]));
  const groups = new Map<string, Map<Element | null, Element>>();
  for (const radio of named) {
    const name = attributeOf(radio, "name")!;
    const forms = groups.get(name) ?? new Map<Element | null, Element>();
    groups.set(name, forms.set(formOwner(realm, radio, ids), radio));
  }
  for (const element of elements) {
    if (!isRadio(element)) continue;
    const winner = groups.get(attributeOf(element, "name") ?? "")?.get(formOwner(realm, element, ids));
    if (winner !== undefined && winner !== element) uncheck(element);
  }
}

/** The `checked` setter. */
export function setChecked(realm: Realm, input: Element, checked: boolean): void {
  realm.refuseWhileMetering();
  realm.ready();
  const radio = input as HTMLInputElement;
  // The group is read first, so that a budget refuses the whole change.
  const others = checked && isRadio(radio) ? radioGroup(realm, radio) : [];
  for (const other of others) uncheck(other);
  setCheckedness(radio, { checked, dirty: true });
}

// ── Selects ────────────────────────────────────────────────────────────────

/** The select an option belongs to: its parent, or its optgroup's parent. */
export function ownerSelect(option: Node): HTMLSelectElement | null {
  let parent = parentOf(option);
  if (parent !== null && isHTML(parent, "optgroup")) parent = parentOf(parent);
  return parent !== null && isSelect(parent) ? parent : null;
}

/** A select's options in order. */
export function* optionsIn(select: Element): IterableIterator<HTMLOptionElement> {
  for (const child of childrenOf(select)) {
    if (isOption(child)) yield child;
    else if (isHTML(child, "optgroup")) {
      for (const inner of childrenOf(child)) if (isOption(inner)) yield inner;
    }
  }
}

const mark = (option: HTMLOptionElement, checked: boolean, dirty = selectedness(option).dirty): void =>
  setSelectedness(option, { checked, dirty });

/** Shows one option at a time, so that one is chosen if none is. */
function isDropDown(select: Element): boolean {
  return (parseNumber(attributeOf(select, "size") ?? "") ?? 1) <= 1;
}

export const optionDisabled = (option: Element): boolean => {
  const parent = parentOf(option)!;
  return (
    attributeOf(option, "disabled") !== null ||
    (isHTML(parent, "optgroup") && attributeOf(parent, "disabled") !== null)
  );
};

/**
 * Restore a single-choice select's invariant. `winner` has just become
 * selected. Without one, the remembered choice stands if it still is one; if
 * not, nothing else is selected, and a drop-down takes its first enabled
 * option.
 */
function settleSelect(realm: Realm, select: HTMLSelectElement, winner: HTMLOptionElement | null): void {
  if (attributeOf(select, "multiple") !== null) return setChosen(select, null);
  const chosen = chosenOf(select);
  const standing = chosen !== null && selectedness(chosen).checked && ownerSelect(chosen) === select ? chosen : null;
  if (winner !== null) {
    if (standing !== null && standing !== winner) mark(standing, false);
    return setChosen(select, winner);
  }
  if (standing !== null || !isDropDown(select)) return setChosen(select, standing);
  let visited = 0;
  for (const option of optionsIn(select)) {
    visited++;
    if (optionDisabled(option)) continue;
    mark(option, true);
    setChosen(select, option);
    break;
  }
  realm.work(visited, true);
}

/** Read every option again: after `multiple` or `size` changed, or a reset. */
function rereadSelect(realm: Realm, select: HTMLSelectElement): void {
  const options = [...optionsIn(select)];
  realm.work(options.length, true);
  const selected = options.filter((option) => selectedness(option).checked);
  if (attributeOf(select, "multiple") === null) {
    for (const option of selected.slice(0, -1)) mark(option, false);
  }
  setChosen(select, null);
  settleSelect(realm, select, selected.at(-1) ?? null);
}

export function setSelected(realm: Realm, element: Element, selected: boolean): void {
  realm.refuseWhileMetering();
  realm.ready();
  const option = element as HTMLOptionElement;
  mark(option, selected, true);
  const select = ownerSelect(option);
  if (select !== null) settleSelect(realm, select, selected ? option : null);
}

export function selectValue(realm: Realm, select: Element): string {
  let visited = 0;
  let value = "";
  for (const option of optionsIn(select)) {
    visited++;
    if (!selectedness(option).checked) continue;
    value = optionValue(option);
    break;
  }
  realm.work(visited);
  return value;
}

export function setSelectValue(realm: Realm, element: Element, value: string): void {
  realm.refuseWhileMetering();
  const select = element as HTMLSelectElement;
  const options = [...optionsIn(select)];
  realm.work(options.length);
  // Read every value before changing any option.
  const match = options.find((option) => optionValue(option) === value) ?? null;
  for (const option of options) mark(option, false);
  if (match !== null) mark(match, true, true);
  setChosen(select, attributeOf(select, "multiple") === null ? match : null);
}

export class HTMLOptionsCollection extends LiveList<HTMLOptionElement> {}

/** The live `options` list, read again only when the subtree changes. */
export function options(realm: Realm, select: Element): HTMLOptionsCollection {
  let version = -1;
  let found: HTMLOptionElement[] = [];
  const read = (): HTMLOptionElement[] => {
    if (version !== versionOf(select)) {
      version = versionOf(select);
      found = [...optionsIn(select)];
      realm.work(found.length);
    }
    return found;
  };
  return makeLive(new HTMLOptionsCollection(), { length: () => read().length, item: (index) => read()[index] });
}

// ── What tree and attribute changes mean ───────────────────────────────────

/** Attributes whose change can move a checkedness or a selection. */
const WATCHED: ReadonlySet<string> = new Set(["checked", "type", "name", "form", "selected", "multiple", "size"]);

/** Before an attribute changes: refuse it here if the walk after it may not run. */
export function attributeChanging(realm: Realm, element: Element, name: string): void {
  if (WATCHED.has(name) && (isInput(element) || isOption(element) || isSelect(element))) realm.ready();
}

export function attributeChanged(realm: Realm, element: Element, name: string): void {
  if (!WATCHED.has(name)) return;
  if (isInput(element)) {
    const state = checkedness(element);
    if (name === "checked") {
      if (state.dirty) return;
      setCheckedness(element, { checked: attributeOf(element, "checked") !== null, dirty: false });
    }
    if (name === "type") retype(element);
    if (checkedness(element).checked && isRadio(element)) settleRadios(realm, [element]);
  } else if (isOption(element) && name === "selected" && !selectedness(element).dirty) {
    const selected = attributeOf(element, "selected") !== null;
    mark(element, selected);
    const select = ownerSelect(element);
    if (select !== null) settleSelect(realm, select, selected ? element : null);
  } else if (isSelect(element) && (name === "multiple" || name === "size")) {
    rereadSelect(realm, element);
  }
}

/** `node` has just been linked into a tree, with inputs or options in it. */
export function inserted(realm: Realm, node: Node): void {
  if (markedInputs(node) > 0) {
    const checked: HTMLInputElement[] = [];
    let visited = 0;
    for (let at: Node | null = node; at !== null; at = following(at, node)) {
      visited++;
      if (isRadio(at as Element) && checkedness(at as HTMLInputElement).checked) checked.push(at as HTMLInputElement);
    }
    realm.work(visited, true);
    settleRadios(realm, checked);
  }
  // Options arrive one by one, or in an optgroup, or inside their own select.
  const arrived = isHTML(node, "optgroup") ? [...childrenOf(node)].filter(isOption) : isOption(node) ? [node] : [];
  const select = arrived.length === 0 ? null : ownerSelect(arrived[0]);
  if (select === null) return;
  const selected = arrived.filter((option) => selectedness(option).checked);
  if (attributeOf(select, "multiple") === null) {
    for (const option of selected.slice(0, -1)) mark(option, false);
  }
  settleSelect(realm, select, selected.at(-1) ?? null);
}

/** Something with options in it has just been unlinked from `parent`. */
export function removed(realm: Realm, parent: Node): void {
  let select: Node | null = parent;
  if (isHTML(select, "optgroup")) select = parentOf(select);
  if (select !== null && isSelect(select)) settleSelect(realm, select, null);
}

// ── Reset ──────────────────────────────────────────────────────────────────

/**
 * Give every control `form` owns its default back. The walk is of the whole
 * tree, because `form="id"` reaches from anywhere in it.
 */
export function restoreDefaults(realm: Realm, form: Element): void {
  const { elements, ids } = survey(realm, rootOf(form));
  const checked: HTMLInputElement[] = [];
  for (const element of elements) {
    if (!(isInput(element) || isTextArea(element) || isSelect(element))) continue;
    if (formOwner(realm, element, ids) !== form) continue;
    if (isSelect(element)) {
      for (const option of optionsIn(element)) {
        setSelectedness(option, { checked: attributeOf(option, "selected") !== null, dirty: false });
      }
      rereadSelect(realm, element);
      continue;
    }
    forgetValue(element);
    if (!isInput(element)) continue;
    setCheckedness(element, { checked: attributeOf(element, "checked") !== null, dirty: false });
    if (isRadio(element) && checkedness(element).checked) checked.push(element);
  }
  settleRadios(realm, checked);
}

// ── Labels ─────────────────────────────────────────────────────────────────

/** Can a `label` name this element? */
export function isLabelable(element: Element): boolean {
  const name = localNameOf(element) ?? "";
  return CONTROLS.has(name) && !(name === "input" && inputType(attributeOf(element, "type")) === "hidden");
}

/** The first labelable element inside `label`. */
export function firstLabelable(realm: Realm, label: Element): Element | null {
  let visited = 0;
  let node = following(label, label);
  for (; node !== null; node = following(node, label)) {
    visited++;
    if (isLabelable(node as Element)) break;
  }
  realm.work(visited, true);
  return node as Element | null;
}

/**
 * The labels of a control, in tree order: those whose `for` names it, and
 * those without `for` around it. A list taken now; it does not change later.
 */
export function labels(realm: Realm, control: Element): NodeList {
  const { elements, ids } = survey(realm, rootOf(control));
  const id = attributeOf(control, "id");
  const named = id !== null && ids.get(id) === control;
  const found = elements.filter((label) => {
    if (!isHTML(label, "label")) return false;
    const wanted = attributeOf(label, "for");
    if (wanted !== null) return named && wanted === id;
    return firstLabelable(realm, label) === control;
  });
  return makeLive(new NodeList(), { length: () => found.length, item: (index) => found[index] });
}

for (const helper of [typeOf, isDisabled, survey, formOwner, isRadio, uncheck, radioGroup, settleRadios, setChecked]) {
  Object.freeze(helper);
}
for (const helper of [ownerSelect, optionsIn, mark, isDropDown, optionDisabled, settleSelect, rereadSelect]) {
  Object.freeze(helper);
}
for (const helper of [setSelected, selectValue, setSelectValue, options, attributeChanging, attributeChanged]) {
  Object.freeze(helper);
}
for (const helper of [inserted, removed, restoreDefaults, isLabelable, firstLabelable, labels]) Object.freeze(helper);
Object.freeze(HTMLOptionsCollection.prototype);
Object.freeze(HTMLOptionsCollection);
