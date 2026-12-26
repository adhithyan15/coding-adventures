/**
 * # The DOM preload: `test-bootstrap --dom` (BR05 §7, CI-S16 R7)
 *
 * React DOM decides at import time whether a DOM exists, and Testing Library
 * binds the body at import time. So the DOM has to be there before the first
 * tested module runs, which only a preload can do. `node --test` starts one
 * process for each test file, and this furnishes that new realm, once, with a
 * closed list of names that nothing can redefine afterwards.
 *
 * This is the only file that may define globals. CI pins its exact bytes
 * (`monkey_patch_policy.py check-realm`), so any edit here needs an edit
 * there, in view of the same review.
 *
 * It is also the application boundary for `dom-env`: the scheduler below is
 * where the host's timer and microtask queue are handed to it, and so is
 * Node's `FormData`, so that what a form is read into is something Node's
 * `fetch` and `Response` can send.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { refuseExistingDom, refuseSharedRealm, requireDomEnvDependency, valuesOf } from "./dom-realm.js";

/** A fixed relative URL: there is no module search to hijack. */
const domEnv = new URL("../../dom-env/", import.meta.url);

refuseSharedRealm(process.execArgv);
refuseExistingDom(globalThis);
requireDomEnvDependency(readFileSync("package.json", "utf8"), resolve(fileURLToPath(domEnv)), (path) =>
  resolve(process.cwd(), path),
);

const { createDomEnvironment } = (await import(new URL("dist/index.js", domEnv).href)) as {
  createDomEnvironment(options: object): object;
};

// The host's own, taken before any test can run.
const { queueMicrotask, setTimeout, clearTimeout, performance } = globalThis;
const scheduler = Object.freeze({
  microtask: (job: () => void): void => queueMicrotask(job),
  frame: (job: (time: number) => void): (() => void) => {
    const timer = setTimeout(() => job(performance.now()), 16);
    return () => clearTimeout(timer);
  },
});

/** Every name this realm gets, beside `window` and `self` (BR05 §7.3). */
const NAMES = Object.freeze([
  "document", "navigator", "location",
  "addEventListener", "removeEventListener", "dispatchEvent",
  "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame", "matchMedia", "devicePixelRatio",
  "Node", "Element", "HTMLElement", "HTMLAnchorElement", "HTMLButtonElement", "HTMLCanvasElement",
  "HTMLFormElement", "HTMLIFrameElement", "HTMLInputElement", "HTMLLabelElement", "HTMLOptionElement",
  "HTMLSelectElement", "HTMLStyleElement", "HTMLTextAreaElement", "SVGElement", "Text", "Comment",
  "EventTarget", "Event", "UIEvent", "MouseEvent", "KeyboardEvent", "FocusEvent", "InputEvent",
  "SubmitEvent", "CustomEvent", "MutationObserver", "FormData",
]);

/** What `dom-env` returns that no test or library looks for as a global. */
const WITHHELD = Object.freeze(["CSSStyleDeclaration"]);

// Read before the realm is furnished: afterwards the name is dom-env's
// constructor, whose objects are still of this class.
const { FormData } = globalThis;
const environment = createDomEnvironment({ window: globalThis, scheduler, FormData });
const installed: (readonly [string, unknown])[] = [
  ["window", globalThis],
  ["self", globalThis],
  ...valuesOf(environment, NAMES, WITHHELD),
];
const realmDescriptors: PropertyDescriptorMap = Object.fromEntries(
  installed.map(([name, value]) => [name, { value, writable: false, enumerable: true, configurable: false }]),
);
Object.defineProperties(globalThis, realmDescriptors);
