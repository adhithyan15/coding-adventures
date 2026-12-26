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
 * owner and the same tree. The checked ones are indexed (`radios.ts`), so
 * settling a group does not walk the tree. A select remembers its chosen option, so adding or
 * removing one of many costs the same as of few (CWE-407).
 *
 * The walks are work for the meter and the task budget (CWE-400). Those that
 * finish a change already made are counted and never refused; the change is
 * refused beforehand instead, once a task's work is spent. A meter that throws
 * during one is heard after the change is complete (`Realm.finishing`).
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
  roomToRetype,
  selectedness,
  setCheckedness,
  setChosen,
  setSelectedness,
} from "./controls.js";
import type { Checkedness, HTMLInputElement, HTMLOptionElement, HTMLSelectElement } from "./controls.js";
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
 * An option takes its select's. `ids` is asked for only if the attribute has
 * to be looked up, so a caller with several to ask surveys the tree once.
 */
export function formOwner(realm: Realm, element: Element, ids?: Ids): Element | null {
  if (isOption(element)) {
    const select = ownerSelect(element);
    return select === null ? null : formOwner(realm, select, ids);
  }
  const wanted = attributeOf(element, "form");
  if (wanted !== null) {
    const root = rootOf(element);
    if (root.nodeType === 9) {
      const found = (ids === undefined ? survey(realm, root).ids : ids()).get(wanted);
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

const nameOf = (radio: Element): string => attributeOf(radio, "name") ?? "";

/** The form around an element. No more work than the walk to its root. */
function formAround(element: Element): Node | null {
  let at = parentOf(element);
  while (at !== null && !isHTML(at, "form")) at = parentOf(at);
  return at;
}

/**
 * Set an input's checkedness and keep the index of checked radios true. It
 * reports no work and cannot throw, so it may be called half way through a
 * change.
 */
export function check(realm: Realm, input: HTMLInputElement, state: Checkedness): void {
  setCheckedness(input, state);
  reindex(realm, input);
}

function reindex(realm: Realm, input: HTMLInputElement): void {
  realm.radios.remove(input);
  const name = nameOf(input);
  if (name === "" || !isRadio(input) || !checkedness(input).checked) return;
  const wanted = attributeOf(input, "form");
  if (wanted === null) realm.radios.add(input, rootOf(input), name, formAround(input));
  else realm.radios.addFloating(input, rootOf(input), name, wanted);
}

export function uncheck(realm: Realm, radio: HTMLInputElement): void {
  check(realm, radio, { checked: false, dirty: checkedness(radio).dirty });
}

/** The ids of a tree, surveyed once and only if somebody asks. */
type Ids = () => ReadonlyMap<string, Element>;

function idsOf(realm: Realm, element: Element): Ids {
  let found: ReadonlyMap<string, Element> | null = null;
  return () => (found ??= survey(realm, rootOf(element)).ids);
}

/**
 * The other **checked** radios of a radio's group: same tree, same form owner,
 * same non-empty name. A form owner is looked up only when there is a radio of
 * that name to compare with.
 */
export function rivals(realm: Realm, radio: Element, ids: Ids = idsOf(realm, radio)): HTMLInputElement[] {
  if (!isRadio(radio)) return [];
  const named = realm.radios.name(rootOf(radio), nameOf(radio));
  if (named === undefined) return [];
  const floating = [...named.floating].filter((other) => other !== radio);
  let found: Element[];
  if (attributeOf(radio, "form") === null && floating.length === 0) {
    found = [...(named.byForm.get(formAround(radio)) ?? [])];
  } else {
    if (floating.length === 0 && named.byForm.size === 0) return [];
    const form = formOwner(realm, radio, ids);
    found = [
      ...((named.byForm.get(form) as ReadonlySet<Element> | undefined) ?? []),
      ...floating.filter((other) => formOwner(realm, other, ids) === form),
    ];
  }
  realm.work(found.length + floating.length, true);
  return found.filter((other) => other !== radio) as HTMLInputElement[];
}

/** Are two radios, by their present names, forms and trees, one group? */
export function sameGroup(realm: Realm, one: Element, other: Element): boolean {
  return (
    isRadio(one) &&
    isRadio(other) &&
    nameOf(one) === nameOf(other) &&
    rootOf(one) === rootOf(other) &&
    formOwner(realm, one) === formOwner(realm, other)
  );
}

/**
 * Each of `inputs`, all in one tree, has just arrived or changed: index it,
 * and if it is a checked radio uncheck the rest of its group. Of two in one
 * group, the later wins.
 */
export function settleRadios(realm: Realm, inputs: readonly HTMLInputElement[]): void {
  if (inputs.length === 0) return;
  for (const input of inputs) realm.radios.remove(input);
  const ids = idsOf(realm, inputs[0]);
  for (const input of inputs) {
    reindex(realm, input);
    if (!checkedness(input).checked) continue;
    for (const other of rivals(realm, input, ids)) uncheck(realm, other);
  }
}

/** The `checked` setter. */
export function setChecked(realm: Realm, input: Element, checked: boolean): void {
  realm.refuseWhileMetering();
  realm.ready();
  const radio = input as HTMLInputElement;
  // The group is read first, so that a budget refuses the whole change.
  const others = checked ? rivals(realm, radio) : [];
  for (const other of others) uncheck(realm, other);
  check(realm, radio, { checked, dirty: true });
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
  realm.finishing(() => {
    mark(option, selected, true);
    const select = ownerSelect(option);
    if (select !== null) settleSelect(realm, select, selected ? option : null);
  });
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
const WATCHED: ReadonlySet<string> = new Set(["checked", "type", "name", "form", "id", "selected", "multiple", "size"]);

/** Before an attribute changes: refuse it here if what follows could not. */
export function attributeChanging(realm: Realm, element: Element, name: string, data: string | null): void {
  if (!WATCHED.has(name)) return;
  const namesForms = name === "id" && realm.radios.anyPointing(rootOf(element));
  if (isInput(element) || isOption(element) || isSelect(element) || isHTML(element, "form") || namesForms) {
    realm.ready();
  }
  if (name === "type" && isInput(element)) roomToRetype(element, data);
}

export function attributeChanged(realm: Realm, element: Element, name: string, old: string | null): void {
  if (!WATCHED.has(name)) return;
  realm.finishing(() => {
    if (name !== "id") followChange(realm, element, name);
    // Any element can take a form's id, or give it up.
    else settlePointing(realm, rootOf(element), [old, attributeOf(element, "id")]);
  });
}

/**
 * Settle the checked radios of `root` whose `form` attribute is one of `ids`:
 * what they name may just have changed, come or gone.
 */
function settlePointing(realm: Realm, root: Node, ids: readonly (string | null)[]): void {
  const affected = new Set<Element>();
  for (const id of ids) {
    if (id !== null) for (const radio of realm.radios.pointingAt(root, id)) affected.add(radio);
  }
  realm.work(affected.size, true);
  settleRadios(realm, [...affected] as HTMLInputElement[]);
}

/**
 * The forms in the `moved` subtrees have just arrived in, or left, the tree at
 * `root`. They are only searched if some checked radio there names a form.
 */
export function formsMoved(realm: Realm, moved: readonly Node[], root: Node): void {
  // Outside a document a `form` attribute names nothing, so no form matters.
  if (root.nodeType !== 9 || !realm.radios.anyPointing(root)) return;
  const ids: (string | null)[] = [];
  let visited = 0;
  for (const node of moved) {
    for (let at: Node | null = node; at !== null; at = following(at, node)) {
      visited++;
      if (isHTML(at, "form")) ids.push(attributeOf(at as Element, "id"));
    }
  }
  realm.work(visited, true);
  settlePointing(realm, root, ids);
}

function followChange(realm: Realm, element: Element, name: string): void {
  if (isInput(element)) {
    if (name === "checked") {
      if (checkedness(element).dirty) return;
      setCheckedness(element, { checked: attributeOf(element, "checked") !== null, dirty: false });
    }
    if (name === "type") retype(element);
    settleRadios(realm, [element]);
  } else if (isOption(element) && name === "selected" && !selectedness(element).dirty) {
    const selected = attributeOf(element, "selected") !== null;
    mark(element, selected);
    const select = ownerSelect(element);
    if (select !== null) settleSelect(realm, select, selected ? element : null);
  } else if (isSelect(element) && (name === "multiple" || name === "size")) {
    rereadSelect(realm, element);
  }
}

/** The inputs of a subtree, in order. */
function inputsIn(realm: Realm, root: Node): HTMLInputElement[] {
  const found: HTMLInputElement[] = [];
  let visited = 0;
  for (let at: Node | null = root; at !== null; at = following(at, root)) {
    visited++;
    if (isInput(at)) found.push(at);
  }
  realm.work(visited, true);
  return found;
}

/** `node` has just been unlinked: its radios are now of its own tree. */
export function detached(realm: Realm, node: Node): void {
  for (const input of inputsIn(realm, node)) reindex(realm, input);
}

/**
 * `nodes` have just been linked into one tree, with inputs or options in them.
 * Their radios are settled together, which surveys the tree once.
 */
export function inserted(realm: Realm, nodes: readonly Node[]): void {
  const inputs: HTMLInputElement[] = [];
  for (const node of nodes) {
    if (markedInputs(node) > 0) for (const input of inputsIn(realm, node)) inputs.push(input);
  }
  settleRadios(realm, inputs);
  settleOptions(realm, nodes);
}

/**
 * Options that arrive together are settled together, as radios are: of those
 * marked `selected` the last wins, whichever node brought it.
 */
function settleOptions(realm: Realm, nodes: readonly Node[]): void {
  // Options arrive one by one, or in an optgroup, or inside their own select.
  const arrived: HTMLOptionElement[] = [];
  for (const node of nodes) {
    if (isOption(node)) arrived.push(node);
    else if (isHTML(node, "optgroup")) {
      for (const child of childrenOf(node)) if (isOption(child)) arrived.push(child);
    }
  }
  // They are all in one tree, under one parent, so they share a select.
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
  realm.finishing(() => {
    const { elements, ids } = survey(realm, rootOf(form));
    const inputs: HTMLInputElement[] = [];
    for (const element of elements) {
      if (!(isInput(element) || isTextArea(element) || isSelect(element))) continue;
      if (formOwner(realm, element, () => ids) !== form) continue;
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
      inputs.push(element);
    }
    settleRadios(realm, inputs);
  });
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

/** Is there anything labelable in this subtree? Each node asked is counted. */
function holdsLabelable(root: Node, visit: () => void): boolean {
  for (let node: Node | null = root; node !== null; node = following(node, root)) {
    visit();
    if (isLabelable(node as Element)) return true;
  }
  return false;
}

/**
 * The `label`s without `for` whose first labelable descendant is `control`:
 * those around it with nothing labelable before it inside them. Found by
 * climbing from the control, so that each node is looked at once however many
 * labels are nested (CWE-407).
 */
function wrappers(realm: Realm, control: Element): Set<Node> {
  const found = new Set<Node>();
  let visited = 0;
  const visit = (): void => void visited++;
  let child: Node = control;
  climb: for (let at = parentOf(control); at !== null; child = at, at = parentOf(at)) {
    visit();
    for (const earlier of childrenOf(at)) {
      if (earlier === child) break;
      // It comes first in every label further out, too.
      if (holdsLabelable(earlier, visit)) break climb;
    }
    if (isHTML(at, "label") && attributeOf(at, "for") === null) found.add(at);
    if (isLabelable(at as Element)) break;
  }
  realm.work(visited, true);
  return found;
}

/**
 * The labels of a control, in tree order: those whose `for` names it, and
 * those without `for` around it. A list taken now; it does not change later.
 */
export function labels(realm: Realm, control: Element): NodeList {
  const { elements, ids } = survey(realm, rootOf(control));
  const id = attributeOf(control, "id");
  const named = id !== null && ids.get(id) === control;
  const around = wrappers(realm, control);
  const found = elements.filter((label) => {
    if (!isHTML(label, "label")) return false;
    const wanted = attributeOf(label, "for");
    return wanted === null ? around.has(label) : named && wanted === id;
  });
  return makeLive(new NodeList(), { length: () => found.length, item: (index) => found[index] });
}

for (const helper of [typeOf, isDisabled, survey, formOwner, isRadio, nameOf, formAround, check, reindex, uncheck]) {
  Object.freeze(helper);
}
for (const helper of [idsOf, rivals, sameGroup, settleRadios, setChecked, ownerSelect, optionsIn, mark, isDropDown]) {
  Object.freeze(helper);
}
for (const helper of [optionDisabled, settleSelect, rereadSelect, setSelected, selectValue, setSelectValue, options]) {
  Object.freeze(helper);
}
for (const helper of [settlePointing, formsMoved, settleOptions]) Object.freeze(helper);
for (const helper of [attributeChanging, attributeChanged, followChange, inputsIn, detached, inserted, removed]) {
  Object.freeze(helper);
}
for (const helper of [restoreDefaults, isLabelable, firstLabelable, holdsLabelable, wrappers, labels]) {
  Object.freeze(helper);
}
Object.freeze(HTMLOptionsCollection.prototype);
Object.freeze(HTMLOptionsCollection);
