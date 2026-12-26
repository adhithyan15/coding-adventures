/**
 * # Errors the port throws
 *
 * Every refusal is a typed error, never a silent truncation or a partial
 * write (BR04 §5.2). A caller, or a test, can tell the three kinds apart:
 *
 * | error | meaning | CWE it guards |
 * |---|---|---|
 * | {@link DomBudgetError} | an operation would pass a {@link DomBudget} limit | 400, 674, 770, 1050 |
 * | {@link DomHandleError} | a value that is not a live handle from *this* port | 20, 416 in spirit, 639 |
 * | {@link DomInputError} | a name, selector, value or hierarchy the contract refuses | 20, 79, 1321 |
 *
 * Messages name the limit or the rule, never the hostile input itself, so an
 * error that reaches a log cannot carry a payload into it (CWE-117).
 */

import type { DomBudget } from "./budget.js";

/** An operation would exceed one of the port's {@link DomBudget} limits. */
export class DomBudgetError extends Error {
  /** Which limit. */
  readonly limit: keyof DomBudget;
  /** The limit's value. */
  readonly max: number;

  constructor(limit: keyof DomBudget, max: number) {
    super(`DomPort budget exceeded: ${limit} (max ${max})`);
    this.name = "DomBudgetError";
    this.limit = limit;
    this.max = max;
  }
}

/**
 * Why a handle was refused:
 *
 * | reason | how it happens |
 * |---|---|
 * | `foreign` | not an object this port made: a forgery, a primitive, or another port's handle |
 * | `retired` | the node was removed; this port never reuses removed nodes |
 * | `kind` | the right port, but the wrong kind of node for the operation |
 */
export type DomHandleProblem = "foreign" | "retired" | "kind";

/** A value passed as a node handle that this port will not accept. */
export class DomHandleError extends Error {
  readonly problem: DomHandleProblem;

  constructor(problem: DomHandleProblem, operation: string) {
    super(`DomPort ${operation}: ${problem} handle`);
    this.name = "DomHandleError";
    this.problem = problem;
  }
}

/** Input the contract refuses: a bad name, selector, value or tree shape. */
export class DomInputError extends Error {
  /** A short stable code, such as `element-name` or `hierarchy`. */
  readonly code: string;

  constructor(code: string, operation: string) {
    super(`DomPort ${operation}: refused (${code})`);
    this.name = "DomInputError";
    this.code = code;
  }
}

/** A fault injected on purpose by a hostile port's fault plan. */
export class DomFaultError extends Error {
  readonly operation: string;

  constructor(operation: string, call: number) {
    super(`DomPort fault injected: ${operation} call ${call}`);
    this.name = "DomFaultError";
    this.operation = operation;
  }
}

Object.freeze(DomBudgetError.prototype);
Object.freeze(DomHandleError.prototype);
Object.freeze(DomInputError.prototype);
Object.freeze(DomFaultError.prototype);
Object.freeze(DomBudgetError);
Object.freeze(DomHandleError);
Object.freeze(DomInputError);
Object.freeze(DomFaultError);
