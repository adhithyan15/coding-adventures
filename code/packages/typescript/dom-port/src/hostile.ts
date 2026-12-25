/**
 * # The hostile DOM: a `DomPort` that misbehaves on purpose
 *
 * Production code must survive a DOM that throws, lies or returns hostile
 * strings, because that is what a real page, a real user and a real browser
 * extension can do (UI92 §7.4: faults are injected at the port, below all
 * Mosaic logic). `createHostileDom` wraps any `DomPort` and follows a
 * {@link FaultPlan} chosen by the test (BR04 §6):
 *
 * | plan field | what it does | CWE it exercises |
 * |---|---|---|
 * | `throwOn` | the n-th call of one operation throws {@link DomFaultError} | 703, 754 |
 * | `rewriteText` | every string read (`tree.text`, `attributes.get`, `attributes.data`, `forms.read("value")`) is replaced | 79, 116, 20, 176 |
 * | `lieAboutGeometry` | `geometry.rect` returns this rectangle (NaN, ∞, negative…) and `elementAt` returns `null`, after the wrapped port has checked the arguments | 20, 369 |
 *
 * Every other behaviour (budgets, handle checks, event dispatch) is the
 * wrapped port's. The wrapper adds no authority: it can only call the port
 * it was given.
 */

import { DomFaultError, DomInputError } from "./errors.js";
import { apply, own } from "./intrinsics.js";
import { type DomPort, type Rect, SUB_PORTS } from "./port.js";

export interface FaultPlan {
  /** Throw on the `call`-th call (1-based) of `operation`, e.g. `"tree.append"`. */
  readonly throwOn?: { readonly operation: string; readonly call: number };
  /** Replace every string the port reads back. Receives the operation and the true value. */
  readonly rewriteText?: (operation: string, value: string) => string;
  /** Report this rectangle for every node, and no element under any point. */
  readonly lieAboutGeometry?: Rect;
}

const STRING_READS = Object.freeze(["tree.text", "attributes.get", "attributes.data", "forms.read"]);

/**
 * The methods wrapped, by sub-port. An allowlist: the wrapper builds its
 * objects from these names, never from whatever keys the inner port has.
 */
const METHODS: { readonly [K in keyof DomPort]: readonly (keyof DomPort[K] & string)[] } = Object.freeze({
  tree: Object.freeze([
    "documentRoot", "create", "append", "remove", "replaceChildren", "setText", "text", "localName",
    "parent", "children", "contains", "query", "queryAll", "closest", "byTagName",
  ] as const),
  attributes: Object.freeze(["get", "set", "remove", "has", "data", "setStyleText"] as const),
  forms: Object.freeze(["read", "write"] as const),
  focus: Object.freeze(["focus", "active"] as const),
  events: Object.freeze(["listen", "dispatch"] as const),
  geometry: Object.freeze(["elementAt", "rect", "capturePointer"] as const),
  components: Object.freeze(["define", "attachShadow", "shadowRoot"] as const),
});

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The plan as checked, private data: each field is read once (CWE-20). */
function checkPlan(plan: FaultPlan): FaultPlan {
  const bad = () => new DomInputError("fault-plan", "createHostileDom");
  if (!isRecord(plan)) throw bad();
  const given = plan as FaultPlan;
  const throwOn = own(given, "throwOn");
  const rewriteText = own(given, "rewriteText");
  const lieAboutGeometry = own(given, "lieAboutGeometry");
  let fault: FaultPlan["throwOn"];
  if (throwOn !== undefined) {
    if (!isRecord(throwOn)) throw bad();
    const operation = own(throwOn, "operation");
    const call = own(throwOn, "call");
    if (typeof operation !== "string" || typeof call !== "number" || !Number.isSafeInteger(call) || call < 1) throw bad();
    fault = Object.freeze({ operation, call });
  }
  if (rewriteText !== undefined && typeof rewriteText !== "function") throw bad();
  let lie: Rect | undefined;
  if (lieAboutGeometry !== undefined) {
    // Any number at all, NaN included: lying is what it is for. But the port
    // hands out this copy, so what is returned is what was checked (CWE-367).
    if (!isRecord(lieAboutGeometry)) throw bad();
    const rect = lieAboutGeometry as Rect;
    const [x, y, width, height] = [own(rect, "x"), own(rect, "y"), own(rect, "width"), own(rect, "height")];
    for (const side of [x, y, width, height]) if (typeof side !== "number") throw bad();
    lie = Object.freeze({ x, y, width, height } as Rect);
  }
  return Object.freeze({ throwOn: fault, rewriteText, lieAboutGeometry: lie });
}

export function createHostileDom(inner: DomPort, faultPlan: FaultPlan): DomPort {
  const badPort = () => new DomInputError("port", "createHostileDom");
  if (!isRecord(inner)) throw badPort();
  const plan = checkPlan(faultPlan);
  const counts = new Map<string, number>();

  const wrapped: Record<string, unknown> = Object.create(null);
  for (const portName of SUB_PORTS) {
    // Own properties only, sub-port and method alike: one that is merely
    // inherited was not written on the port given (CWE-1321).
    const sub = own(inner, portName) as unknown as Record<string, (...args: unknown[]) => unknown>;
    if (!isRecord(sub)) throw badPort();
    const out: Record<string, unknown> = Object.create(null);
    for (const method of METHODS[portName]) {
      // Read once: the port given now is the port wrapped.
      const real = own(sub, method);
      if (typeof real !== "function") throw badPort();
      const operation = `${portName}.${method}`;
      out[method] = Object.freeze((...args: unknown[]): unknown => {
        const call = (counts.get(operation) ?? 0) + 1;
        counts.set(operation, call);
        if (plan.throwOn?.operation === operation && plan.throwOn.call === call) {
          throw new DomFaultError(operation, call);
        }
        // Not `real.apply`: a holder of the inner port can give it one (CWE-471).
        const result = apply(real, sub, args);
        // The lie replaces the answer, not the call: the wrapped port has
        // checked the handle or the point by now (CWE-20).
        if (plan.lieAboutGeometry !== undefined) {
          if (operation === "geometry.rect") return plan.lieAboutGeometry;
          if (operation === "geometry.elementAt") return null;
        }
        if (plan.rewriteText !== undefined && typeof result === "string" && STRING_READS.includes(operation)) {
          const rewritten: unknown = plan.rewriteText(operation, result);
          if (typeof rewritten !== "string") throw new DomInputError("not-a-string", operation);
          return rewritten;
        }
        return result;
      });
    }
    wrapped[portName] = Object.freeze(out);
  }
  return Object.freeze(wrapped) as unknown as DomPort;
}

Object.freeze(createHostileDom.prototype);
Object.freeze(createHostileDom);
