/**
 * # Form controls
 *
 * Each control keeps its state in private fields, and `value` and `checked`
 * are accessors on the control's **own** prototype (BR05 §6.2). React's value
 * tracker reads that accessor's descriptor and defines its own on the
 * instance, which calls through:
 *
 * ```text
 *   input            own "value" (React's)  ──► notes the new value
 *     │                                          │ calls
 *   HTMLInputElement.prototype "value"  ◄────────┘ stores it, privately
 * ```
 *
 * A control has no own property until someone defines one.
 *
 * ## Value and default value
 *
 * ```text
 *   value="a" (attribute) ──► defaultValue
 *                        └──► value, until something sets `value` (dirty)
 * ```
 *
 * `checked`/`defaultChecked` and `selected`/`defaultSelected` work the same
 * way, each with its own dirty state.
 *
 * Every accessor first proves its receiver: a setter borrowed and called on
 * another element throws before anything changes (CWE-843).
 */
import { HTMLElement, attributeOf } from "./element.js";
import { DomError } from "./errors.js";
import type { LiveList } from "./lists.js";
import { withinBytes, utf8LengthUpTo } from "./names.js";
import { budgetOf, charge, childrenOf, following, markFormPart, Node, NodeList, Text, textOf } from "./node.js";
import { realmOf } from "./target.js";
import { collapseSpace, inputType, modeOf, normalizeNewlines, sanitize } from "./values.js";

/** An input's checkedness and whether something has set it. */
export interface Checkedness {
  readonly checked: boolean;
  readonly dirty: boolean;
}

export let isInput: (node: Node) => node is HTMLInputElement;
export let isSelect: (node: Node) => node is HTMLSelectElement;
export let isOption: (node: Node) => node is HTMLOptionElement;
export let isTextArea: (node: Node) => node is HTMLTextAreaElement;
export let checkedness: (input: HTMLInputElement) => Checkedness;
export let setCheckedness: (input: HTMLInputElement, state: Checkedness) => void;
/** Forget a set value, giving its bytes back. */
export let forgetValue: (control: HTMLInputElement | HTMLTextAreaElement) => void;
/** Bring an input's stored value in line with a new `type`. */
export let retype: (input: HTMLInputElement) => void;
/** What `value` answers, read from private state, not through the getter. */
export const optionValue = Object.freeze(
  (option: HTMLOptionElement): string => attributeOf(option, "value") ?? collapseSpace(allText(option)),
);
export let areaValue: (area: HTMLTextAreaElement) => string;
export let inputValue: (input: HTMLInputElement) => string;
export let selectedness: (option: HTMLOptionElement) => Checkedness;
export let setSelectedness: (option: HTMLOptionElement, state: Checkedness) => void;
/** The option a single-choice select has selected, as last settled. */
export let chosenOf: (select: HTMLSelectElement) => HTMLOptionElement | null;
export let setChosen: (select: HTMLSelectElement, option: HTMLOptionElement | null) => void;

/** A reflected string attribute, read from the store. */
const text = (element: HTMLElement, name: string): string => attributeOf(element, name) ?? "";
const flag = (element: HTMLElement, name: string): boolean => attributeOf(element, name) !== null;

function setFlag(element: HTMLElement, name: string, value: unknown): void {
  if (value) element.setAttribute(name, "");
  else element.removeAttribute(name);
}

/**
 * Count a value set by script with its tree. The setters bound it first, and
 * `charge` refuses a change made from inside the meter.
 */
function keep(control: HTMLElement, value: string, old: string | null): string {
  const size = (of: string): number => utf8LengthUpTo(of, budgetOf(control).maxValueBytes);
  charge(control, size(value) - (old === null ? 0 : size(old)));
  return value;
}

function formOf(element: HTMLElement): HTMLFormElement | null {
  const realm = realmOf(element);
  realm.ready(); // a search by `form="id"` is not repeated past the budget
  return realm.behaviour.formOf(realm, element) as HTMLFormElement | null;
}

function labelsOf(element: HTMLElement): NodeList {
  const realm = realmOf(element);
  realm.ready();
  return realm.behaviour.labels(realm, element);
}

export class HTMLButtonElement extends HTMLElement {
  #mine(): this {
    return this;
  }
  get value(): string {
    return text(this.#mine(), "value");
  }
  set value(value: string) {
    this.#mine().setAttribute("value", value);
  }
  /** `submit`, unless the attribute says `reset` or `button`. */
  get type(): string {
    const type = inputType(attributeOf(this.#mine(), "type"));
    return type === "reset" || type === "button" ? type : "submit";
  }
  set type(value: string) {
    this.#mine().setAttribute("type", value);
  }
  get name(): string {
    return text(this.#mine(), "name");
  }
  set name(value: string) {
    this.#mine().setAttribute("name", value);
  }
  get disabled(): boolean {
    return flag(this.#mine(), "disabled");
  }
  set disabled(value: boolean) {
    setFlag(this.#mine(), "disabled", value);
  }
  get form(): HTMLFormElement | null {
    return formOf(this.#mine());
  }
  get labels(): NodeList {
    return labelsOf(this.#mine());
  }
}

export class HTMLFormElement extends HTMLElement {
  #mine(): this {
    return this;
  }
  get name(): string {
    return text(this.#mine(), "name");
  }
  set name(value: string) {
    this.#mine().setAttribute("name", value);
  }
  /** Fires `reset`, then restores defaults unless it was cancelled. */
  reset(): void {
    const realm = realmOf(this.#mine());
    realm.behaviour.reset(realm, this);
  }
}

export class HTMLInputElement extends HTMLElement {
  #checked = false;
  #dirtyChecked = false;
  /** A value set by script; `null` while it follows the attribute. */
  #value: string | null = null;

  static {
    isInput = (node): node is HTMLInputElement => #value in node;
    checkedness = (input) => ({ checked: input.#checked, dirty: input.#dirtyChecked });
    setCheckedness = (input, { checked, dirty }) => {
      input.#checked = checked;
      input.#dirtyChecked = dirty;
    };
    forgetValue = (control) => {
      if (isTextArea(control)) forgetText(control);
      else if (control.#value !== null) {
        keep(control, "", control.#value);
        control.#value = null;
      }
    };
    inputValue = (input) => input.#current();
    retype = (input) => {
      const type = inputType(attributeOf(input, "type"));
      const mode = modeOf(type);
      if (input.#value === null) return;
      // Still keeping a value: clean it for the new type, once and for all.
      if (mode === "value") {
        input.#value = keep(input, input.#clean(type, input.#value), input.#value);
        return;
      }
      // Leaving "value" mode: a set value moves into the attribute if it can.
      const kept = input.#value;
      forgetValue(input);
      if (mode === "filename" || kept === "") return;
      try {
        input.setAttribute("value", kept);
      } catch (error) {
        // No room for the attribute's name: keep the value where it was.
        input.#value = keep(input, kept, null);
        throw error;
      }
    };
  }

  constructor(...args: ConstructorParameters<typeof HTMLElement>) {
    super(...args);
    markFormPart(this, "input");
  }

  #clean(type: string, value: string): string {
    return sanitize(type, value, {
      min: attributeOf(this, "min"),
      max: attributeOf(this, "max"),
      step: attributeOf(this, "step"),
      value: attributeOf(this, "value"),
    });
  }

  /** The value for the type the input has now, cleaned. */
  #current(): string {
    const type = inputType(attributeOf(this, "type"));
    const stored = this.#value;
    switch (modeOf(type)) {
      case "value":
        return this.#clean(type, stored ?? text(this, "value"));
      case "default":
        return text(this, "value");
      case "default/on":
        return attributeOf(this, "value") ?? "on";
      default:
        return "";
    }
  }

  get value(): string {
    return this.#current();
  }

  set value(value: string) {
    const old = this.#value; // the brand: nothing is touched for another element
    const given = value === null ? "" : `${value}`;
    const type = inputType(attributeOf(this, "type"));
    const mode = modeOf(type);
    if (mode === "filename") {
      // There are no files to name.
      if (given !== "") throw new DomError("InvalidStateError", "value");
    } else if (mode !== "value") this.setAttribute("value", given);
    else {
      withinBytes(given, budgetOf(this), "maxValueBytes");
      this.#value = keep(this, this.#clean(type, given), old);
    }
  }

  get defaultValue(): string {
    this.#value;
    return text(this, "value");
  }
  set defaultValue(value: string) {
    this.#value;
    this.setAttribute("value", value);
  }

  get checked(): boolean {
    return this.#checked;
  }
  set checked(value: boolean) {
    this.#checked; // the brand
    const realm = realmOf(this);
    realm.behaviour.setChecked(realm, this, Boolean(value));
  }
  get defaultChecked(): boolean {
    this.#checked;
    return flag(this, "checked");
  }
  set defaultChecked(value: boolean) {
    this.#checked;
    setFlag(this, "checked", value);
  }

  get type(): string {
    this.#value;
    return inputType(attributeOf(this, "type"));
  }
  set type(value: string) {
    this.#value;
    this.setAttribute("type", value);
  }
  get name(): string {
    this.#value;
    return text(this, "name");
  }
  set name(value: string) {
    this.#value;
    this.setAttribute("name", value);
  }
  get disabled(): boolean {
    this.#value;
    return flag(this, "disabled");
  }
  set disabled(value: boolean) {
    this.#value;
    setFlag(this, "disabled", value);
  }
  get multiple(): boolean {
    this.#value;
    return flag(this, "multiple");
  }
  set multiple(value: boolean) {
    this.#value;
    setFlag(this, "multiple", value);
  }
  get min(): string {
    this.#value;
    return text(this, "min");
  }
  set min(value: string) {
    this.#value;
    this.setAttribute("min", value);
  }
  get max(): string {
    this.#value;
    return text(this, "max");
  }
  set max(value: string) {
    this.#value;
    this.setAttribute("max", value);
  }
  get step(): string {
    this.#value;
    return text(this, "step");
  }
  set step(value: string) {
    this.#value;
    this.setAttribute("step", value);
  }
  get form(): HTMLFormElement | null {
    this.#value;
    return formOf(this);
  }
  /** `null` for a hidden input, which nothing can label. */
  get labels(): NodeList | null {
    this.#value;
    return inputType(attributeOf(this, "type")) === "hidden" ? null : labelsOf(this);
  }
}

/** A textarea's default value: the text of its own text children. */
const childText = (element: Node): string => {
  let joined = "";
  for (const child of childrenOf(element)) if (child.nodeType === 3) joined += textOf(child as Text);
  return joined;
};

/** All the text of an option, for one with no `value` attribute. */
function allText(element: Node): string {
  let joined = "";
  for (let node = following(element, element); node !== null; node = following(node, element)) {
    if (node.nodeType === 3) joined += textOf(node as Text);
  }
  return joined;
}

let forgetText: (area: HTMLTextAreaElement) => void;

export class HTMLTextAreaElement extends HTMLElement {
  #value: string | null = null;

  static {
    isTextArea = (node): node is HTMLTextAreaElement => #value in node;
    areaValue = (area) => normalizeNewlines(area.#value ?? childText(area));
    forgetText = (area) => {
      if (area.#value === null) return;
      keep(area, "", area.#value);
      area.#value = null;
    };
  }

  get value(): string {
    return areaValue(this);
  }
  set value(value: string) {
    const old = this.#value;
    const given = value === null ? "" : `${value}`;
    withinBytes(given, budgetOf(this), "maxValueBytes");
    this.#value = keep(this, normalizeNewlines(given), old);
  }
  get defaultValue(): string {
    this.#value;
    return childText(this);
  }
  set defaultValue(value: string) {
    this.#value;
    this.textContent = value;
  }
  get type(): string {
    this.#value;
    return "textarea";
  }
  get name(): string {
    this.#value;
    return text(this, "name");
  }
  set name(value: string) {
    this.#value;
    this.setAttribute("name", value);
  }
  get disabled(): boolean {
    this.#value;
    return flag(this, "disabled");
  }
  set disabled(value: boolean) {
    this.#value;
    setFlag(this, "disabled", value);
  }
  get form(): HTMLFormElement | null {
    this.#value;
    return formOf(this);
  }
  get labels(): NodeList {
    this.#value;
    return labelsOf(this);
  }
}

export class HTMLOptionElement extends HTMLElement {
  #selected = false;
  #dirty = false;

  static {
    isOption = (node): node is HTMLOptionElement => #selected in node;
    selectedness = (option) => ({ checked: option.#selected, dirty: option.#dirty });
    setSelectedness = (option, { checked, dirty }) => {
      option.#selected = checked;
      option.#dirty = dirty;
    };
  }

  constructor(...args: ConstructorParameters<typeof HTMLElement>) {
    super(...args);
    markFormPart(this, "option");
  }

  /** The attribute, or else the option's text with its spaces collapsed. */
  get value(): string {
    this.#selected;
    return optionValue(this);
  }
  set value(value: string) {
    this.#selected;
    this.setAttribute("value", value);
  }
  get selected(): boolean {
    return this.#selected;
  }
  set selected(value: boolean) {
    this.#selected;
    const realm = realmOf(this);
    realm.behaviour.setSelected(realm, this, Boolean(value));
  }
  get defaultSelected(): boolean {
    this.#selected;
    return flag(this, "selected");
  }
  set defaultSelected(value: boolean) {
    this.#selected;
    setFlag(this, "selected", value);
  }
  get disabled(): boolean {
    this.#selected;
    return flag(this, "disabled");
  }
  set disabled(value: boolean) {
    this.#selected;
    setFlag(this, "disabled", value);
  }
  /** The form of the select it is in. */
  get form(): HTMLFormElement | null {
    this.#selected;
    return formOf(this);
  }
}

export class HTMLSelectElement extends HTMLElement {
  #chosen: HTMLOptionElement | null = null;
  #options: LiveList<HTMLOptionElement> | null = null;

  static {
    isSelect = (node): node is HTMLSelectElement => #chosen in node;
    chosenOf = (select) => select.#chosen;
    setChosen = (select, option) => {
      select.#chosen = option;
    };
  }

  constructor(...args: ConstructorParameters<typeof HTMLElement>) {
    super(...args);
    markFormPart(this, "select");
  }

  /** The value of the first selected option, or the empty string. */
  get value(): string {
    this.#chosen;
    const realm = realmOf(this);
    return realm.behaviour.selectValue(realm, this);
  }
  set value(value: string) {
    this.#chosen;
    const realm = realmOf(this);
    realm.behaviour.setSelectValue(realm, this, `${value}`);
  }
  /** Live, in tree order: options, and those in an `optgroup`. */
  get options(): LiveList<HTMLOptionElement> {
    this.#chosen;
    const realm = realmOf(this);
    return (this.#options ??= realm.behaviour.options(realm, this));
  }
  get multiple(): boolean {
    this.#chosen;
    return flag(this, "multiple");
  }
  set multiple(value: boolean) {
    this.#chosen;
    setFlag(this, "multiple", value);
  }
  get type(): string {
    this.#chosen;
    return flag(this, "multiple") ? "select-multiple" : "select-one";
  }
  get name(): string {
    this.#chosen;
    return text(this, "name");
  }
  set name(value: string) {
    this.#chosen;
    this.setAttribute("name", value);
  }
  get disabled(): boolean {
    this.#chosen;
    return flag(this, "disabled");
  }
  set disabled(value: boolean) {
    this.#chosen;
    setFlag(this, "disabled", value);
  }
  get form(): HTMLFormElement | null {
    this.#chosen;
    return formOf(this);
  }
  get labels(): NodeList {
    this.#chosen;
    return labelsOf(this);
  }
}

for (const helper of [text, flag, setFlag, keep, formOf, labelsOf, childText, allText]) Object.freeze(helper);
