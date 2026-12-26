/**
 * Test helpers. The `window` is a plain object made here: dom-env only holds
 * what it is given (BR05 §1), so no test needs a global.
 */
import { createDomEnvironment } from "../src/index.js";
import type { DomEnvBudget, DomEnvironment, Node } from "../src/index.js";

export function env(budget?: Partial<DomEnvBudget>): DomEnvironment {
  return createDomEnvironment(budget === undefined ? { window: {} } : { window: {}, budget });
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
