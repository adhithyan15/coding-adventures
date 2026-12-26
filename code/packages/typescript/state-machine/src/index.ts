/**
 * State Machine Library — formal automata for parsing, protocols, and hardware.
 *
 * === What is this library? ===
 *
 * This library provides composable, traceable state machines — the foundational
 * abstraction behind parsers, network protocols, hardware controllers, and much
 * more. It covers the full spectrum of automata theory:
 *
 * - **DFA** (Deterministic Finite Automaton): exactly one transition per
 *   (state, input) pair. The simplest and most efficient machine.
 *
 * - **NFA** (Non-deterministic Finite Automaton): multiple transitions allowed,
 *   including epsilon (empty) transitions. Easier to construct for complex
 *   patterns, can be converted to an equivalent DFA.
 *
 * - **DFA Minimization**: partition refinement to find the smallest DFA that
 *   recognizes the same language.
 *
 * - **PDA** (Pushdown Automaton): a finite automaton with a stack, capable of
 *   recognizing context-free languages like balanced parentheses and nested HTML.
 *
 * - **Modal State Machine**: multiple sub-machines (modes) with transitions
 *   between them. The practical tool for context-sensitive tokenization (e.g.,
 *   an HTML tokenizer that switches modes for tags, scripts, and stylesheets).
 *
 * Every transition in every machine type is traced, making the library ideal
 * for learning, debugging, and the coding-adventures philosophy of tracing
 * computations all the way to logic gates.
 *
 * @module state-machine
 */

export { DFA, MAX_LISTED_WARNING_ITEMS } from "./dfa.js";
export { SmError, StateMachineError } from "./errors.js";
export { MAX_STATES, MAX_SYMBOLS, MAX_WORK } from "./limits.js";
export { minimize } from "./minimize.js";
export type { MinimizeOptions } from "./minimize.js";
export { ModalStateMachine } from "./modal.js";
export type { ModeTransitionRecord } from "./modal.js";
export { MAX_DEFINITION_BYTES, MAX_NAME_BYTES } from "./names.js";
export {
  EPSILON,
  MAX_CONVERSION_WORK,
  MAX_DFA_STATES,
  NFA,
  stateSetName,
} from "./nfa.js";
export type { ToDfaOptions } from "./nfa.js";
export type { PDATraceEntry, PDATransition } from "./pda.js";
export {
  EpsilonLimitError,
  MAX_EPSILON_STEPS,
  MAX_STACK_DEPTH,
  PushdownAutomaton,
  StackLimitError,
} from "./pda.js";
export { MAX_RENDER_BYTES, MAX_TABLE_CELLS } from "./render.js";
export type {
  ControlDefinition,
  ControlTransition,
  Finding,
  FindingKind,
  TableError,
  TableResult,
  TableStep,
} from "./table.js";
export {
  TableRun,
  check,
  checkBindings,
  definitionFromStatesJson,
  diagramIsCurrent,
  toMermaid,
  vectorsJson,
} from "./table.js";
export type { Action, Event, State, TransitionRecord } from "./types.js";
export { transitionKey } from "./types.js";
