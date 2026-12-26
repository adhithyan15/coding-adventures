/**
 * # The DOM preload: `test-bootstrap --dom` (BR05 §7, CI-S16 R7)
 *
 * React DOM decides at import time whether a DOM exists, and Testing Library
 * binds the body at import time. So the DOM has to be there before the first
 * tested module runs, which only a preload can do. `node --test` starts one
 * process for each test file, and this furnishes that new realm, once, with a
 * closed list of names that nothing can redefine afterwards.
 *
 * This is the only file that may define globals. CI pins its exact bytes and
 * those of `dom-realm.ts`, its checks (`monkey_patch_policy.py check-realm`),
 * so any edit to either needs an edit there, in view of the same review. The
 * values installed come from `dom-env`'s built output, which that pin does
 * not cover.
 *
 * It is also the application boundary for `dom-env`: the scheduler below is
 * where the host's timer and microtask queue are handed to it, and so is
 * Node's `FormData`, so that what a form is read into is something Node's
 * `fetch` and `Response` can send.
 */
import { closeSync, constants, fstatSync, lstatSync, openSync, readSync } from "node:fs";
import { resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { refuseExistingDom, refuseOtherNames, refuseSharedRealm, requireDomEnvDependency } from "./dom-realm.js";

/** A fixed relative URL: there is no module search to hijack. */
const domEnv = new URL("../../dom-env/", import.meta.url);

/**
 * The manifest of the package under test: a regular file, not a link, and no
 * larger than a manifest has reason to be. The message never changes, so what
 * a link might point at cannot reach a log.
 */
function readManifest(): string {
  const limit = 64 * 1024;
  try {
    // Where the platform has no O_NOFOLLOW, this is what refuses a link.
    if (lstatSync("package.json").isFile()) {
      const file = openSync("package.json", constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
      try {
        const bytes = Buffer.alloc(limit + 1);
        let length = 0;
        for (let read = -1; read !== 0 && length < bytes.length; length += read) {
          read = readSync(file, bytes, length, bytes.length - length, null);
        }
        // Asked of the open file: it may have been swapped since `lstat`.
        if (length <= limit && fstatSync(file).isFile()) return bytes.toString("utf8", 0, length);
      } finally {
        closeSync(file);
      }
    }
  } catch {
    // Said below, without the host's own words.
  }
  throw new Error("--dom: package.json must be a readable regular file of at most 64 KiB");
}

// Each check throws to refuse; nothing it might return is read.
refuseSharedRealm(process.execArgv);
refuseExistingDom("window" in globalThis, "document" in globalThis);
requireDomEnvDependency(readManifest(), resolve(fileURLToPath(domEnv)), (path) => resolve(process.cwd(), path));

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
refuseOtherNames(environment, NAMES, WITHHELD);
// The pairs are built here, from this file's list, by exact name.
const installed: (readonly [string, unknown])[] = [
  ["window", globalThis],
  ["self", globalThis],
  ...NAMES.map((name) => [name, Object.getOwnPropertyDescriptor(environment, name)?.value] as const),
];
const realmDescriptors: PropertyDescriptorMap = Object.fromEntries(
  installed.map(([name, value]) => [name, { value, writable: false, enumerable: true, configurable: false }]),
);
Object.defineProperties(globalThis, realmDescriptors);
