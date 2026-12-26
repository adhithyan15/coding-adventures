/**
 * # One environment: a document and the classes it is made of
 *
 * `createDomEnvironment` returns objects and defines no global (BR05 §1).
 * The `window` is **injected**: dom-env only hands it back as
 * `document.defaultView`, and never reads from or writes to it. The test
 * runner (slice 8) passes its own realm and installs the returned names.
 *
 * The result's keys are the names those objects have on a browser's
 * `window`. Each call makes a new document with its own budget; the classes
 * are shared and frozen.
 */
import { createDomEnvBudget } from "./budget.js";
import { stepOf } from "./meter.js";
import type { DomEnvMeter } from "./meter.js";
import type { DomEnvBudget } from "./budget.js";
import { Document } from "./document.js";
import { ELEMENT_CLASSES } from "./element.js";
import { CONSTRUCT, EventTarget, Node, Text } from "./node.js";

export interface DomEnvironmentOptions {
  /** What `document.defaultView` returns. */
  readonly window: object;
  /** Limits to use instead of the defaults. */
  readonly budget?: Partial<DomEnvBudget>;
  /** Hears the work this environment does; nothing does by default. */
  readonly meter?: DomEnvMeter;
}

export type DomEnvironment = Readonly<typeof ELEMENT_CLASSES> & {
  readonly document: Document;
  readonly EventTarget: typeof EventTarget;
  readonly Node: typeof Node;
  readonly Text: typeof Text;
};

export function createDomEnvironment(options: DomEnvironmentOptions): DomEnvironment {
  // Own properties only, each read once (CWE-1321, CWE-367).
  if (typeof options !== "object" || options === null) throw new TypeError("options must be an object");
  const window = Object.hasOwn(options, "window") ? options.window : undefined;
  const budget = Object.hasOwn(options, "budget") ? options.budget : undefined;
  const meter = Object.hasOwn(options, "meter") ? options.meter : undefined;
  if (typeof window !== "object" || window === null) throw new TypeError("options.window must be an object");
  return Object.freeze({
    document: new Document(CONSTRUCT, createDomEnvBudget(budget), window, stepOf(meter)),
    EventTarget,
    Node,
    Text,
    ...ELEMENT_CLASSES,
  });
}

Object.freeze(createDomEnvironment.prototype);
Object.freeze(createDomEnvironment);
