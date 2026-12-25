/**
 * The errors of the state machines: a fixed list of codes, fixed messages.
 *
 * === Why codes and not sentences? ===
 *
 * A caller has to tell "your input has no rule" apart from "your machine is
 * too big". Matching on the words of a message is fragile, and a message that
 * *quotes the input* is worse: names come from outside, so an error that
 * repeats them copies secrets, or forged log lines, into whatever prints it
 * (CWE-209).
 *
 * So every error here is one of the cases of the Warrant contract
 * (code/specs/contracts/state-machine/, "SM-001 onwards in declaration
 * order"), with a message that never changes with the input.
 *
 * The offending value is still useful while debugging, so it is kept in the
 * `value` field. That field is *not enumerable*: `console.log(error)` and
 * `JSON.stringify(error)` do not show it. Reading it is a deliberate act.
 *
 *     error.code    "UNKNOWN_SYMBOL"
 *     error.message "Event is not in the alphabet"
 *     error.value   "<whatever the caller passed>"      (only if you ask)
 *
 * @module errors
 */

/**
 * The contract's error cases, in its order (SM-001 onwards). Append only.
 * Not every case is raised by this package yet; README.md of the contract
 * records which limits are still missing.
 */
export const SmError = Object.freeze({
  EMPTY_STATE_SET: "EMPTY_STATE_SET",
  EMPTY_ALPHABET: "EMPTY_ALPHABET",
  INVALID_NAME: "INVALID_NAME",
  DUPLICATE_NAME: "DUPLICATE_NAME",
  UNKNOWN_STATE: "UNKNOWN_STATE",
  UNKNOWN_SYMBOL: "UNKNOWN_SYMBOL",
  UNKNOWN_STACK_SYMBOL: "UNKNOWN_STACK_SYMBOL",
  UNKNOWN_MODE: "UNKNOWN_MODE",
  DUPLICATE_TRANSITION: "DUPLICATE_TRANSITION",
  NO_TRANSITION: "NO_TRANSITION",
  NAME_COLLISION: "NAME_COLLISION",
  ACTIONS_NOT_PRESERVED: "ACTIONS_NOT_PRESERVED",
  INVALID_LIMIT: "INVALID_LIMIT",
  STATE_LIMIT_EXCEEDED: "STATE_LIMIT_EXCEEDED",
  SYMBOL_LIMIT_EXCEEDED: "SYMBOL_LIMIT_EXCEEDED",
  TRANSITION_LIMIT_EXCEEDED: "TRANSITION_LIMIT_EXCEEDED",
  NAME_LIMIT_EXCEEDED: "NAME_LIMIT_EXCEEDED",
  DEFINITION_LIMIT_EXCEEDED: "DEFINITION_LIMIT_EXCEEDED",
  MODE_LIMIT_EXCEEDED: "MODE_LIMIT_EXCEEDED",
  PUSH_LIMIT_EXCEEDED: "PUSH_LIMIT_EXCEEDED",
  INPUT_LIMIT_EXCEEDED: "INPUT_LIMIT_EXCEEDED",
  STACK_LIMIT_EXCEEDED: "STACK_LIMIT_EXCEEDED",
  EPSILON_LIMIT_EXCEEDED: "EPSILON_LIMIT_EXCEEDED",
  TRACE_LIMIT_EXCEEDED: "TRACE_LIMIT_EXCEEDED",
  WORK_LIMIT_EXCEEDED: "WORK_LIMIT_EXCEEDED",
  TABLE_LIMIT_EXCEEDED: "TABLE_LIMIT_EXCEEDED",
} as const);

/** One of the {@link SmError} cases. */
export type SmError = (typeof SmError)[keyof typeof SmError];

/**
 * An error from a state machine.
 *
 * @example
 * ```typescript
 * try {
 *   turnstile.process(untrustedWord);
 * } catch (error) {
 *   if (error instanceof StateMachineError && error.code === SmError.UNKNOWN_SYMBOL) {
 *     // handle it; error.value holds the word
 *   }
 * }
 * ```
 */
export class StateMachineError extends Error {
  override name = "StateMachineError";

  /** Which case of the contract this is. */
  readonly code: SmError;

  /** The offending input, if there is one. Not enumerable; see above. */
  declare readonly value: unknown;

  constructor(code: SmError, message: string, value?: unknown) {
    super(message);
    this.code = code;
    Object.defineProperty(this, "value", { value, enumerable: false });
  }
}
