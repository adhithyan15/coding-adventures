/**
 * # One environment: a document and the classes it is made of
 *
 * `createDomEnvironment` returns objects and defines no global (BR05 §1).
 * The `window` is **injected**: dom-env only hands it back, as
 * `document.defaultView`, as the last step of an event's path and as the
 * `view` of focus events. It never reads from or writes to it. The window's
 * three listener methods are returned beside the classes, because dom-env
 * cannot put them on an object it does not write to. The test runner (slice 8)
 * passes its own realm and installs the returned names.
 *
 * The result's keys are the names those objects have on a browser's
 * `window`. Each call makes a new document with its own budget; the classes
 * are shared and frozen.
 *
 * This file is where the parts are wired together: the tree asks its
 * {@link Realm} to dispatch or focus, and the realm was given the functions
 * that do it.
 */
import { activationFinder, clicker, formActions } from "./activation.js";
import { createDomEnvBudget } from "./budget.js";
import type { DomEnvBudget } from "./budget.js";
import { dispatch } from "./dispatch.js";
import { Document } from "./document.js";
import { EVENT_CLASSES } from "./events.js";
import type { Event } from "./events.js";
import { blur, focus, tabIndexOf } from "./focus.js";
import { FormData, formDataOver } from "./formdata.js";
import type { FormDataHost } from "./formdata.js";
import {
  attributeChanged,
  attributeChanging,
  detached,
  formsMoved,
  formOwner,
  inserted,
  labels,
  options as optionList,
  removed,
  selectValue,
  setChecked,
  setSelected,
  setSelectValue,
} from "./forms.js";
import { ELEMENT_CLASSES } from "./registry.js";
import { setInnerHTML, serialize } from "./markup.js";
import { computedStyle, inlineStyle } from "./styles.js";
import { CSSStyleDeclaration } from "./style.js";
import { isElement } from "./element.js";
import type { Element } from "./element.js";
import { closest, matches, querySelector, querySelectorAll } from "./selectors.js";
import { stepOf } from "./meter.js";
import type { DomEnvMeter } from "./meter.js";
import { schedulerOf } from "./scheduler.js";
import type { DomEnvScheduler } from "./scheduler.js";
import { LOCATION, matchMedia, NAVIGATOR } from "./window.js";
import type { MediaQueryList } from "./window.js";
import { Comment, CONSTRUCT, Node, Text } from "./node.js";
import { MutationObserver } from "./observers.js";
import { Realm } from "./realm.js";
import type { Behaviour } from "./realm.js";
import { constructibleEventTarget, EventTarget, realmOf } from "./target.js";
import { DomError } from "./errors.js";
import type { EventListenerValue, ListenerOptions } from "./target.js";

export interface DomEnvironmentOptions {
  /** What `document.defaultView` returns. */
  readonly window: object;
  /** Limits to use instead of the defaults. */
  readonly budget?: Partial<DomEnvBudget>;
  /** Hears the work this environment does; nothing does by default. */
  readonly meter?: DomEnvMeter;
  /** What runs observer callbacks and frames; without one they are refused. */
  readonly scheduler?: DomEnvScheduler;
  /**
   * The class `window.FormData` makes its objects with, so that the host's
   * `fetch` recognises them. Without it they are dom-env's own.
   */
  readonly FormData?: FormDataHost;
  /** Told what a listener threw. By default it is rethrown asynchronously. */
  readonly reportError?: (error: unknown) => void;
}

/**
 * A rejected promise nobody handles: Node, and `node:test`, fail on it. It is
 * the language's own way to throw later, and needs no host timer.
 */
function rethrowLater(error: unknown): void {
  void Promise.reject(error);
}

export type DomEnvironment = Readonly<typeof ELEMENT_CLASSES> &
  Readonly<typeof EVENT_CLASSES> & {
    readonly document: Document;
    readonly EventTarget: typeof EventTarget;
    readonly Node: typeof Node;
    readonly Text: typeof Text;
    readonly Comment: typeof Comment;
    readonly CSSStyleDeclaration: typeof CSSStyleDeclaration;
    readonly getComputedStyle: (element: Element, pseudoElement?: string | null) => CSSStyleDeclaration;
    readonly FormData: typeof FormData;
    readonly MutationObserver: typeof MutationObserver;
    readonly navigator: typeof NAVIGATOR;
    readonly location: typeof LOCATION;
    readonly devicePixelRatio: number;
    readonly matchMedia: (query: string) => MediaQueryList;
    readonly requestAnimationFrame: (callback: (time: number) => void) => number;
    readonly cancelAnimationFrame: (handle: number) => void;
    /** The `window`'s own listener methods; they need no `this`. */
    readonly addEventListener: (type: string, callback: EventListenerValue, options?: boolean | ListenerOptions) => void;
    readonly removeEventListener: (type: string, callback: EventListenerValue, options?: boolean | ListenerOptions) => void;
    readonly dispatchEvent: (event: Event) => boolean;
  };

export function createDomEnvironment(options: DomEnvironmentOptions): DomEnvironment {
  // Own properties only, each read once (CWE-1321, CWE-367).
  if (typeof options !== "object" || options === null) throw new TypeError("options must be an object");
  const window = Object.hasOwn(options, "window") ? options.window : undefined;
  const budget = Object.hasOwn(options, "budget") ? options.budget : undefined;
  const meter = Object.hasOwn(options, "meter") ? options.meter : undefined;
  const report = (Object.hasOwn(options, "reportError") ? options.reportError : undefined) ?? rethrowLater;
  const scheduler = schedulerOf(Object.hasOwn(options, "scheduler") ? options.scheduler : undefined);
  const host = Object.hasOwn(options, "FormData") ? options.FormData : undefined;
  if (host !== undefined && typeof host !== "function") throw new TypeError("options.FormData must be a class");
  if (typeof window !== "object" || window === null) throw new TypeError("options.window must be an object");
  if (typeof report !== "function") throw new TypeError("options.reportError must be a function");

  const forms = formActions();
  const activationFor = activationFinder(forms);
  let windowTarget: EventTarget;
  const behaviour: Behaviour = Object.freeze({
    dispatch: (realm: Realm, target: EventTarget, event: unknown, reserved?: boolean) =>
      dispatch(realm, windowTarget, activationFor, target, event, reserved),
    focus,
    blur,
    tabIndex: tabIndexOf,
    click: clicker(),
    setChecked,
    setSelected,
    selectValue,
    setSelectValue,
    options: optionList,
    formOf: formOwner,
    labels,
    reset: forms.reset,
    attributeChanging,
  detached,
  formsMoved,
    attributeChanged,
    inserted,
    removed,
    matches,
    closest,
    querySelector,
    querySelectorAll,
    serialize,
    setInnerHTML,
    style: inlineStyle,
  });
  const realm = new Realm(createDomEnvBudget(budget), stepOf(meter), window, report, behaviour, scheduler);
  windowTarget = new EventTarget(CONSTRUCT, realm, window);
  return Object.freeze({
    document: new Document(CONSTRUCT, realm),
    EventTarget: constructibleEventTarget(realm),
    Node,
    Text,
    Comment,
    CSSStyleDeclaration,
    FormData: host === undefined ? FormData : formDataOver(host),
    MutationObserver,
    navigator: NAVIGATOR,
    location: LOCATION,
    devicePixelRatio: 1,
    matchMedia: Object.freeze((query: string): MediaQueryList => matchMedia(realm, query)),
    requestAnimationFrame: Object.freeze((callback: (time: number) => void): number => realm.frames.request(callback)),
    cancelAnimationFrame: Object.freeze((...handle: [number]): void => realm.frames.cancel(...handle)),
    getComputedStyle: Object.freeze((element: Element, pseudo?: string | null): CSSStyleDeclaration => {
      // This environment's elements only: it is this budget that pays.
      if (typeof element !== "object" || element === null || !isElement(element)) {
        throw new TypeError("dom-env getComputedStyle: not an element");
      }
      if (realmOf(element) !== realm) throw new DomError("WrongDocumentError", "getComputedStyle");
      return computedStyle(realm, element, pseudo);
    }),
    ...ELEMENT_CLASSES,
    ...EVENT_CLASSES,
    addEventListener: Object.freeze(
      (type: string, callback: EventListenerValue, options?: boolean | ListenerOptions): void =>
        windowTarget.addEventListener(type, callback, options),
    ),
    removeEventListener: Object.freeze(
      (type: string, callback: EventListenerValue, options?: boolean | ListenerOptions): void =>
        windowTarget.removeEventListener(type, callback, options),
    ),
    dispatchEvent: Object.freeze((event: Event): boolean => windowTarget.dispatchEvent(event)),
  });
}

Object.freeze(rethrowLater);
Object.freeze(createDomEnvironment.prototype);
Object.freeze(createDomEnvironment);
