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
 * | `lieAboutGeometry` | `geometry.rect` returns this rectangle (NaN, ∞, negative…) and `elementAt` returns `null` | 20, 369 |
 *
 * Every other behaviour (budgets, handle checks, event dispatch) is the
 * wrapped port's. The wrapper adds no authority: it can only call the port
 * it was given.
 */

import { DomFaultError, DomInputError } from "./errors.js";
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

export function createHostileDom(inner: DomPort, plan: FaultPlan): DomPort {
  const counts = new Map<string, number>();
  if (plan.throwOn !== undefined && (!Number.isSafeInteger(plan.throwOn.call) || plan.throwOn.call < 1)) {
    throw new DomInputError("fault-plan", "createHostileDom");
  }

  const wrapped: Record<string, unknown> = Object.create(null);
  for (const portName of SUB_PORTS) {
    const sub = inner[portName] as unknown as Record<string, (...args: unknown[]) => unknown>;
    const out: Record<string, unknown> = Object.create(null);
    for (const method of Object.keys(sub)) {
      const operation = `${portName}.${method}`;
      out[method] = (...args: unknown[]): unknown => {
        const call = (counts.get(operation) ?? 0) + 1;
        counts.set(operation, call);
        if (plan.throwOn?.operation === operation && plan.throwOn.call === call) {
          throw new DomFaultError(operation, call);
        }
        if (plan.lieAboutGeometry !== undefined) {
          if (operation === "geometry.rect") return plan.lieAboutGeometry;
          if (operation === "geometry.elementAt") return null;
        }
        const result = sub[method](...args);
        if (plan.rewriteText !== undefined && typeof result === "string" && STRING_READS.includes(operation)) {
          return plan.rewriteText(operation, result);
        }
        return result;
      };
    }
    wrapped[portName] = Object.freeze(out);
  }
  return Object.freeze(wrapped) as unknown as DomPort;
}
