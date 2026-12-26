/**
 * # Errors dom-env throws
 *
 * Every refusal is a typed error, never a silent truncation and never a
 * half-done tree change (BR05 §3).
 *
 * | error | meaning | CWE it guards |
 * |---|---|---|
 * | {@link DomBudgetError} | a {@link DomEnvBudget} limit would be passed | 400, 674, 770 |
 * | {@link DomRefusedError} | something dom-env refuses on principle, such as a `script` element | 79, 94 |
 * | {@link DomError} | what a browser reports as a `DOMException` | 20 |
 * | {@link DomNotImplementedError} | a member a later BR05 slice delivers | |
 *
 * Messages name the rule or the limit, never the hostile input, so an error
 * that reaches a log cannot carry a payload into it (CWE-117).
 *
 * `DomError` is not Node's `DOMException`: the library takes nothing from the
 * host's globals. It carries the same `name`, which is what callers test.
 */
/** An operation would exceed one of the {@link DomEnvBudget} limits. */
export class DomBudgetError extends Error {
  /** Which limit. */
  readonly limit: keyof DomEnvBudget;
  /** The limit's value. */
  readonly max: number;

  constructor(limit: keyof DomEnvBudget, max: number) {
    super(`dom-env budget exceeded: ${limit} (max ${max})`);
    this.name = "DomBudgetError";
    this.limit = limit;
    this.max = max;
  }
}

type DomEnvBudget = import("./budget.js").DomEnvBudget;

/** Something dom-env will not create or accept, whatever the budget. */
export class DomRefusedError extends Error {
  constructor(what: string) {
    super(`dom-env refuses ${what}`);
    this.name = "DomRefusedError";
  }
}

/** The names a browser's `DOMException` would carry for these refusals. */
export type DomErrorName =
  | "HierarchyRequestError"
  | "InvalidCharacterError"
  | "InvalidStateError"
  | "NamespaceError"
  | "NoModificationAllowedError"
  | "NotFoundError"
  | "SyntaxError"
  | "WrongDocumentError";

/** A DOM rule was broken; `name` is the DOM standard's error name. */
export class DomError extends Error {
  constructor(name: DomErrorName, operation: string) {
    super(`dom-env ${operation}: ${name}`);
    this.name = name;
  }
}

/** A selector outside the subset of BR05 §6.5. The text is never quoted. */
export class DomSyntaxError extends DomError {
  constructor(operation: string) {
    super("SyntaxError", operation);
  }
}

/** A member that belongs to a later slice of BR05 §9, named by its number. */
export class DomNotImplementedError extends Error {
  constructor(member: string, slice: number) {
    super(`${member} is not implemented in dom-env slice ${slice}`);
    this.name = "DomNotImplementedError";
  }
}

// Exported classes and prototypes are frozen by their owner (CWE-471, CWE-1321).
for (const exported of [DomBudgetError, DomRefusedError, DomError, DomSyntaxError, DomNotImplementedError]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
