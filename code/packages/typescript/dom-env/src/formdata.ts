/**
 * # `FormData`
 *
 * The names and values a form would submit, in tree order. Node's own class
 * cannot read a form, so dom-env has one (BR05 §6.2). **Nothing is ever
 * submitted**: this is a list in memory (CWE-918).
 *
 * | control | entry |
 * |---|---|
 * | text-like input, textarea | its value |
 * | checkbox, radio | its value, if checked |
 * | select | one per selected option |
 * | button, input button | only the submitter |
 * | disabled, or without a name | none |
 * | file input | none: there are no files |
 */
import {
  areaValue,
  checkedness,
  inputValue,
  isInput,
  isOption,
  isSelect,
  isTextArea,
  optionValue,
  selectedness,
} from "./controls.js";
import type { HTMLFormElement } from "./controls.js";
import { attributeOf, isHTML, localNameOf } from "./element.js";
import type { Element } from "./element.js";
import { formOwner, isDisabled, optionDisabled, optionsIn, survey, typeOf } from "./forms.js";
import { rootOf } from "./node.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";

type Entry = [name: string, value: string];

const BUTTONS: ReadonlySet<string> = new Set(["submit", "image", "reset", "button"]);

/** Is this button, or button-like input, one that submits? */
function submits(element: Element): boolean {
  const type = typeOf(element);
  if (localNameOf(element) === "button") return type !== "reset" && type !== "button";
  return isInput(element) && (type === "submit" || type === "image");
}

/** The entries one control gives. */
function entriesOf(element: Element, submitter: Element | null): Entry[] {
  const name = attributeOf(element, "name") ?? "";
  const tag = localNameOf(element);
  const button = tag === "button" || (isInput(element) && BUTTONS.has(typeOf(element)));
  if (button && element !== submitter) return [];
  if (isDisabled(element)) return [];
  if (isInput(element) && typeOf(element) === "image") {
    const prefix = name === "" ? "" : `${name}.`;
    return [
      [`${prefix}x`, "0"],
      [`${prefix}y`, "0"],
    ];
  }
  if (name === "") return [];
  if (button) return [[name, attributeOf(element, "value") ?? ""]];
  if (isTextArea(element)) return [[name, areaValue(element)]];
  if (isSelect(element)) {
    return [...optionsIn(element)]
      .filter((option) => selectedness(option).checked && !optionDisabled(option))
      .map((option): Entry => [name, optionValue(option)]);
  }
  if (!isInput(element)) return [];
  const type = typeOf(element);
  if (type === "file") return [];
  if ((type === "checkbox" || type === "radio") && !checkedness(element).checked) return [];
  return [[name, inputValue(element)]];
}

/** Every entry of `form`, as if `submitter` had sent it. */
function collect(realm: Realm, form: Element, submitter: Element | null): Entry[] {
  if (submitter !== null && !(submits(submitter) && formOwner(realm, submitter) === form)) {
    throw new TypeError("FormData: the submitter is not a submit button of this form");
  }
  const { elements, ids } = survey(realm, rootOf(form));
  return elements
    .filter((element) => !isOption(element) && formOwner(realm, element, ids) === form)
    .flatMap((element) => entriesOf(element, submitter));
}

export class FormData {
  #entries: Entry[] = [];

  constructor(form?: HTMLFormElement, submitter?: Element | null) {
    if (form === undefined) return;
    if (typeof form !== "object" || form === null || !isHTML(form, "form")) {
      throw new TypeError("FormData: not a dom-env form");
    }
    const realm = realmOf(form);
    realm.ready();
    this.#entries = collect(realm, form, submitter ?? null);
  }

  append(name: string, value: string): void {
    this.#entries.push([`${name}`, `${value}`]);
  }

  delete(name: string): void {
    this.#entries = this.#entries.filter(([key]) => key !== `${name}`);
  }

  get(name: string): string | null {
    return this.#entries.find(([key]) => key === `${name}`)?.[1] ?? null;
  }

  getAll(name: string): string[] {
    return this.#entries.filter(([key]) => key === `${name}`).map(([, value]) => value);
  }

  has(name: string): boolean {
    return this.get(name) !== null;
  }

  /** Replace the first entry of this name and drop the rest, or append. */
  set(name: string, value: string): void {
    const key = `${name}`;
    const at = this.#entries.findIndex(([other]) => other === key);
    if (at < 0) return this.append(key, value);
    this.#entries = this.#entries.filter(([other], index) => other !== key || index === at);
    this.#entries[at] = [key, `${value}`];
  }

  forEach(callback: (value: string, name: string, data: FormData) => void, thisArg?: unknown): void {
    for (const [name, value] of this.#entries) Reflect.apply(callback, thisArg, [value, name, this]);
  }

  *entries(): IterableIterator<Entry> {
    for (const [name, value] of this.#entries) yield [name, value];
  }

  *keys(): IterableIterator<string> {
    for (const [name] of this.#entries) yield name;
  }

  *values(): IterableIterator<string> {
    for (const [, value] of this.#entries) yield value;
  }

  [Symbol.iterator](): IterableIterator<Entry> {
    return this.entries();
  }
}

for (const helper of [submits, entriesOf, collect]) Object.freeze(helper);
Object.freeze(FormData.prototype);
Object.freeze(FormData);
