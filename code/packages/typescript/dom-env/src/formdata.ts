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
import { DEFAULT_DOM_ENV_BUDGET } from "./budget.js";
import type { DomEnvBudget } from "./budget.js";
import { attributeOf, isHTML, localNameOf } from "./element.js";
import type { Element } from "./element.js";
import { DomBudgetError } from "./errors.js";
import { formOwner, isDisabled, optionDisabled, optionsIn, survey, typeOf } from "./forms.js";
import { utf8LengthUpTo } from "./names.js";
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

/** The entries one control gives, one at a time so each can be bounded. */
function* entriesOf(element: Element, submitter: Element | null): IterableIterator<Entry> {
  const name = attributeOf(element, "name") ?? "";
  const tag = localNameOf(element);
  const button = tag === "button" || (isInput(element) && BUTTONS.has(typeOf(element)));
  if (button && element !== submitter) return;
  if (isDisabled(element)) return;
  if (isInput(element) && typeOf(element) === "image") {
    const prefix = name === "" ? "" : `${name}.`;
    yield [`${prefix}x`, "0"];
    yield [`${prefix}y`, "0"];
    return;
  }
  if (name === "") return;
  if (button) yield [name, attributeOf(element, "value") ?? ""];
  else if (isTextArea(element)) yield [name, areaValue(element)];
  else if (isSelect(element)) {
    for (const option of optionsIn(element)) {
      if (selectedness(option).checked && !optionDisabled(option)) yield [name, optionValue(option)];
    }
  } else if (isInput(element)) {
    const type = typeOf(element);
    if (type === "file") return;
    if ((type === "checkbox" || type === "radio") && !checkedness(element).checked) return;
    yield [name, inputValue(element)];
  }
}

/** Every entry of `form`, as if `submitter` had sent it. */
function* collect(realm: Realm, form: Element, submitter: Element | null): IterableIterator<Entry> {
  if (submitter !== null && !(submits(submitter) && formOwner(realm, submitter) === form)) {
    throw new TypeError("FormData: the submitter is not a submit button of this form");
  }
  const { elements, ids } = survey(realm, rootOf(form));
  for (const element of elements) {
    if (!isOption(element) && formOwner(realm, element, () => ids) === form) yield* entriesOf(element, submitter);
  }
}

/**
 * A list belongs to no tree, so each counts itself: at most
 * `maxFormDataEntries` entries, and names and values within
 * `maxTextOutputBytes`. One read from a form has that form's budget; an empty
 * one made by hand has the default.
 */
export class FormData {
  #entries: Entry[] = [];
  #bytes = 0;
  #budget: DomEnvBudget = DEFAULT_DOM_ENV_BUDGET;

  constructor(form?: HTMLFormElement, submitter?: Element | null) {
    if (form === undefined) return;
    if (typeof form !== "object" || form === null || !isHTML(form, "form")) {
      throw new TypeError("FormData: not a dom-env form");
    }
    const realm = realmOf(form);
    realm.ready();
    this.#budget = realm.budget;
    for (const [name, value] of collect(realm, form, submitter ?? null)) this.#push(name, value);
  }

  /** The bytes of an entry, counted no further than the limit. */
  #size([name, value]: Entry): number {
    const { maxTextOutputBytes } = this.#budget;
    return utf8LengthUpTo(name, maxTextOutputBytes) + utf8LengthUpTo(value, maxTextOutputBytes);
  }

  #total(entries: readonly Entry[]): number {
    return entries.reduce((sum, entry) => sum + this.#size(entry), 0);
  }

  /** Replace the list, or refuse and keep the old one. */
  #room(count: number, bytes: number): void {
    const { maxFormDataEntries, maxTextOutputBytes } = this.#budget;
    if (count > maxFormDataEntries) throw new DomBudgetError("maxFormDataEntries", maxFormDataEntries);
    if (bytes > maxTextOutputBytes) throw new DomBudgetError("maxTextOutputBytes", maxTextOutputBytes);
  }

  #push(name: string, value: string): void {
    const entry: Entry = [name, value];
    const bytes = this.#bytes + this.#size(entry);
    this.#room(this.#entries.length + 1, bytes);
    this.#entries.push(entry);
    this.#bytes = bytes;
  }

  // Every method turns its arguments into strings before it reads the list:
  // a `toString` may change it (CWE-367).

  append(name: string, value: string): void {
    this.#push(`${name}`, `${value}`);
  }

  delete(name: string): void {
    const key = `${name}`;
    this.#bytes -= this.#total(this.#entries.filter(([other]) => other === key));
    this.#entries = this.#entries.filter(([other]) => other !== key);
  }

  get(name: string): string | null {
    const key = `${name}`;
    return this.#entries.find(([other]) => other === key)?.[1] ?? null;
  }

  getAll(name: string): string[] {
    const key = `${name}`;
    return this.#entries.filter(([other]) => other === key).map(([, value]) => value);
  }

  has(name: string): boolean {
    return this.get(name) !== null;
  }

  /** Replace the first entry of this name and drop the rest, or append. */
  set(name: string, value: string): void {
    const key = `${name}`;
    const entry: Entry = [key, `${value}`];
    const at = this.#entries.findIndex(([other]) => other === key);
    if (at < 0) return this.#push(...entry);
    const bytes = this.#bytes - this.#total(this.#entries.filter(([other]) => other === key)) + this.#size(entry);
    const next = this.#entries.filter(([other], index) => other !== key || index === at);
    next[at] = entry;
    this.#room(next.length, bytes);
    this.#entries = next;
    this.#bytes = bytes;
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

/** What a caller's own `FormData` class has to offer. */
export type FormDataHost = new () => { append(name: string, value: string): void };

/**
 * `window.FormData` built on the caller's class, so that what it makes is what
 * the caller's `fetch` and `Response` recognise (Node's own class cannot read a
 * form). The result shares that class's prototype: with no form it makes an
 * ordinary empty one, with a form it appends what the form would submit, read
 * and bounded by {@link FormData}.
 */
export function formDataOver(host: FormDataHost): typeof FormData {
  const own = function FormData_(form?: HTMLFormElement, submitter?: Element | null): object {
    if (new.target === undefined) throw new TypeError("FormData: use new");
    // Read the form first: a refused one makes nothing.
    const entries = form === undefined ? [] : [...new FormData(form, submitter)];
    const data = Reflect.construct(host, [], new.target) as InstanceType<FormDataHost>;
    for (const [name, value] of entries) data.append(name, value);
    return data;
  };
  own.prototype = host.prototype;
  Object.freeze(own);
  return own as unknown as typeof FormData;
}

for (const helper of [submits, entriesOf, collect, formDataOver]) Object.freeze(helper);
Object.freeze(FormData.prototype);
Object.freeze(FormData);
