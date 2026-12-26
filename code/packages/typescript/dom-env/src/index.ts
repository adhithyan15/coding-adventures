/**
 * `@coding-adventures/dom-env`: a repo-owned DOM for testing React apps
 * (BR05). Importing this module defines no global and has no effect.
 *
 * Exported: the factory, its budget, `resetDocument`, the error types, the namespaces, and
 * the *types* of the nodes. Node classes are reached through the environment
 * that `createDomEnvironment` returns, as they are through `window`.
 */
export { createDomEnvBudget, DEFAULT_DOM_ENV_BUDGET } from "./budget.js";
export type { Attr, DOMTokenList, NamedNodeMap } from "./attributes.js";
export type { Document } from "./document.js";
export type {
  CustomEvent,
  CustomEventInit,
  Event,
  EventInit,
  FocusEvent,
  FocusEventInit,
  InputEvent,
  InputEventInit,
  KeyboardEvent,
  KeyboardEventInit,
  ModifierInit,
  MouseEvent,
  MouseEventInit,
  SubmitEvent,
  SubmitEventInit,
  UIEvent,
  UIEventInit,
} from "./events.js";
export type { EventHandler } from "./handlers.js";
export type { AbortState, EventListenerValue, EventTarget, ListenerOptions } from "./target.js";
export type {
  HTMLButtonElement,
  HTMLFormElement,
  HTMLInputElement,
  HTMLOptionElement,
  HTMLSelectElement,
  HTMLTextAreaElement,
} from "./controls.js";
export type { Element, ElementNamespace, HTMLElement, HTMLIFrameElement, SVGElement } from "./element.js";
export type { FormData } from "./formdata.js";
export type { HTMLOptionsCollection } from "./forms.js";
export type { CharacterData, Comment, HTMLCollection, Node, NodeList, Text } from "./node.js";
export type { CSSStyleDeclaration } from "./style.js";
export type { DomEnvBudget } from "./budget.js";
export type { DomEnvironment, DomEnvironmentOptions } from "./environment.js";
export type { DomErrorName } from "./errors.js";
export type { DomEnvMeter } from "./meter.js";
export type { MutationCallback, MutationObserver, MutationObserverInit, MutationRecord } from "./observers.js";
export type { DomEnvScheduler } from "./scheduler.js";
export type { MediaQueryList } from "./window.js";
export { HTML_NAMESPACE, SVG_NAMESPACE } from "./element.js";
export { resetDocument } from "./document.js";
export { createDomEnvironment } from "./environment.js";
export { DomBudgetError, DomError, DomSyntaxError, DomRefusedError } from "./errors.js";
