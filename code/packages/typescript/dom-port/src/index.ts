/**
 * # @coding-adventures/dom-port
 *
 * A narrow DOM capability (BR04 §5, UI92 §7), and two test implementations
 * of it. Code that needs a DOM takes a `DomPort` as a parameter; nothing in
 * this package, or in code written against it, names an ambient global.
 *
 * ```ts
 * import { createDomBudget, createRecordingDom } from "@coding-adventures/dom-port";
 *
 * const { port, control } = createRecordingDom({ budget: createDomBudget() });
 * const button = port.tree.create("button");
 * port.tree.setText(button, "Go");
 * port.tree.append(port.tree.documentRoot(), button);
 * control.click(button);
 * ```
 */

export {
  type DomBudget,
  DEFAULT_DOM_BUDGET,
  createDomBudget,
  attenuateBudget,
  utf8LengthUpTo,
} from "./budget.js";
export { DomBudgetError, DomFaultError, DomHandleError, DomInputError, type DomHandleProblem } from "./errors.js";
export {
  type AttributePort,
  type ComponentLifecycle,
  type ComponentPort,
  type DomEvent,
  type DomEventInit,
  type DomListener,
  type DomPort,
  type EventPort,
  type EventTarget,
  type FocusPort,
  type FormPort,
  type FormState,
  type GeometryPort,
  type NodeHandle,
  type Rect,
  type TreePort,
  ANIMATION_ELEMENTS,
  ANIMATION_VALUE_ATTRIBUTES,
  REFUSED_ELEMENTS,
  SUB_PORTS,
  URL_ATTRIBUTES,
} from "./port.js";
export {
  type RecordedCall,
  type RecordingControl,
  type RecordingDom,
  type RecordingOptions,
  createRecordingDom,
  isScriptUrl,
} from "./recording.js";
export { type FaultPlan, createHostileDom } from "./hostile.js";
export { parseSelector, matches, type SelectorList, type Matchable } from "./selector.js";
