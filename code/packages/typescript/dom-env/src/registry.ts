/**
 * # Which class each element gets
 *
 * Every element class, the reservations for members of later slices, and what
 * each HTML and SVG element shares: focus, `click` and the `on…` handlers. It
 * sits above `element.ts` and `controls.ts`, so neither imports the other back.
 */
import {
  HTMLButtonElement,
  HTMLFormElement,
  HTMLInputElement,
  HTMLOptionElement,
  HTMLSelectElement,
  HTMLTextAreaElement,
} from "./controls.js";
import {
  Element,
  HTMLAnchorElement,
  HTMLCanvasElement,
  HTMLElement,
  HTMLIFrameElement,
  HTMLLabelElement,
  HTMLStyleElement,
  SVGElement,
} from "./element.js";
import { installHandlers } from "./handlers.js";
import { reserve } from "./later.js";
import { realmOf } from "./target.js";

/** Every element class, under the name it has on a browser's `window`. */
export const ELEMENT_CLASSES = Object.freeze({
  Element,
  HTMLElement,
  HTMLAnchorElement,
  HTMLButtonElement,
  HTMLCanvasElement,
  HTMLFormElement,
  HTMLIFrameElement,
  HTMLInputElement,
  HTMLLabelElement,
  HTMLOptionElement,
  HTMLSelectElement,
  HTMLStyleElement,
  HTMLTextAreaElement,
  SVGElement,
});

/**
 * Which class an HTML tag gets. A `Map`, so that `createElement("constructor")`
 * finds nothing instead of `Object.prototype.constructor` (CWE-1321).
 */
const BY_TAG: ReadonlyMap<string, typeof HTMLElement> = new Map<string, typeof HTMLElement>([
  ["a", HTMLAnchorElement],
  ["button", HTMLButtonElement],
  ["canvas", HTMLCanvasElement],
  ["form", HTMLFormElement],
  ["iframe", HTMLIFrameElement],
  ["input", HTMLInputElement],
  ["label", HTMLLabelElement],
  ["option", HTMLOptionElement],
  ["select", HTMLSelectElement],
  ["style", HTMLStyleElement],
  ["textarea", HTMLTextAreaElement],
]);

export function htmlClassFor(localName: string): typeof HTMLElement {
  return BY_TAG.get(localName) ?? HTMLElement;
}

// ── Reserved for later slices (see `later.ts`) ─────────────────────────────

reserve(Element.prototype, 5, ["matches", "closest", "querySelector", "querySelectorAll"]);
reserve(Element.prototype, 6, ["innerHTML", "outerHTML"]);
reserve(Element.prototype, 7, ["clientWidth"]);
reserve(HTMLElement.prototype, 6, ["hidden"]);
reserve(HTMLCanvasElement.prototype, 7, ["getContext", "width", "height"]);

// What HTML and SVG elements share in a browser.
for (const prototype of [HTMLElement.prototype, SVGElement.prototype]) {
  installHandlers(prototype);
  Object.defineProperties(prototype, {
    focus: {
      value: Object.freeze(function (this: HTMLElement) {
        const realm = realmOf(this);
        realm.behaviour.focus(realm, this);
      }),
    },
    blur: {
      value: Object.freeze(function (this: HTMLElement) {
        const realm = realmOf(this);
        realm.behaviour.blur(realm, this);
      }),
    },
    tabIndex: {
      get: Object.freeze(function (this: HTMLElement) {
        return realmOf(this).behaviour.tabIndex(this);
      }),
      set: Object.freeze(function (this: HTMLElement, value: number) {
        this.setAttribute("tabindex", `${Number(value) | 0}`);
      }),
    },
  });
  reserve(prototype, 6, ["style"]);
}

// Only HTML elements can be clicked by script.
Object.defineProperty(HTMLElement.prototype, "click", {
  value: Object.freeze(function (this: HTMLElement) {
    const realm = realmOf(this);
    realm.behaviour.click(realm, this);
  }),
});

for (const exported of Object.values(ELEMENT_CLASSES)) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
Object.freeze(htmlClassFor);
