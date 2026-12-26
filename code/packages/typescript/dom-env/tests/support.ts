/**
 * Test helpers. The `window` is a plain object made here: dom-env only holds
 * what it is given (BR05 §1), so no test needs a global.
 */
import { createDomEnvironment } from "../src/index.js";
import type { DomEnvBudget, DomEnvironment, HTMLElement, Node } from "../src/index.js";

export function env(budget?: Partial<DomEnvBudget>): DomEnvironment {
  return createDomEnvironment(budget === undefined ? { window: {} } : { window: {}, budget });
}

/**
 * A fake meter. It counts, and past `fuel` it throws, so a test of a cost that
 * has turned quadratic fails at once instead of running for hours.
 */
export class CountingMeter {
  total = 0;
  fuel = Infinity;

  step(amount: number): void {
    this.total += amount;
    if (this.total > this.fuel) throw new Error("out of fuel");
  }
}

export function metered(budget: Partial<DomEnvBudget> = {}): DomEnvironment & { meter: CountingMeter } {
  const meter = new CountingMeter();
  return { ...createDomEnvironment({ window: {}, budget, meter }), meter };
}

/** A compact picture of a tree, written without recursion. */
export function outline(root: Node): string {
  const out: string[] = [];
  const stack: (Node | string)[] = [root];
  while (stack.length > 0) {
    const item = stack.pop()!;
    if (typeof item === "string") {
      out.push(item);
      continue;
    }
    if (item.nodeType === 3) {
      out.push(JSON.stringify(item.nodeValue));
      continue;
    }
    out.push(`<${item.nodeName}>`);
    stack.push(`</${item.nodeName}>`);
    stack.push(...[...item.childNodes].reverse());
  }
  return out.join("");
}

/** An environment that collects what listeners throw instead of rethrowing it. */
export function reporting(budget: Partial<DomEnvBudget> = {}): DomEnvironment & { errors: unknown[]; window: object } {
  const errors: unknown[] = [];
  const window = {};
  const made = createDomEnvironment({ window, budget, reportError: (error) => errors.push(error) });
  return { ...made, errors, window };
}

/** `<div><p><button></button></p></div>` in the body. */
export function nest(made: DomEnvironment): { div: HTMLElement; p: HTMLElement; button: HTMLElement } {
  const div = made.document.body!.appendChild(made.document.createElement("div"));
  const p = div.appendChild(made.document.createElement("p"));
  const button = p.appendChild(made.document.createElement("button"));
  button.setAttribute("type", "button");
  return { div, p, button };
}

/** What `run` threw, or `undefined`. */
export function thrownBy(run: () => unknown): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  return undefined;
}
