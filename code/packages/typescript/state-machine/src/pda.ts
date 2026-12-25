/**
 * Pushdown Automaton (PDA) — a finite automaton with a stack.
 *
 * === What is a PDA? ===
 *
 * A PDA is a state machine augmented with a **stack** — an unbounded LIFO
 * (last-in, first-out) data structure. The stack gives the PDA the ability
 * to "remember" things that a finite automaton cannot, like how many open
 * parentheses it has seen.
 *
 * This extra memory is exactly what is needed to recognize **context-free
 * languages** — the class of languages that includes balanced parentheses,
 * nested HTML tags, arithmetic expressions, and most programming language
 * syntax.
 *
 * === The Chomsky Hierarchy Connection ===
 *
 *     Regular languages    subset of  Context-free languages  subset of  Context-sensitive  subset of  RE
 *     (DFA/NFA)                       (PDA)                              (LBA)                         (TM)
 *
 * A DFA can recognize "does this string match the pattern a*b*?" but CANNOT
 * recognize "does this string have equal numbers of a's and b's?" — that
 * requires counting, and a DFA has no memory beyond its finite state.
 *
 * A PDA can recognize "a^n b^n" (n a's followed by n b's) because it can
 * push an 'a' for each 'a' it reads, then pop an 'a' for each 'b'. If the
 * stack is empty at the end, the counts match.
 *
 * === Formal Definition ===
 *
 *     PDA = (Q, Sigma, Gamma, delta, q0, Z0, F)
 *
 *     Q  = finite set of states
 *     Sigma = input alphabet
 *     Gamma = stack alphabet (may differ from Sigma)
 *     delta = transition function: Q x (Sigma | {epsilon}) x Gamma -> P(Q x Gamma*)
 *     q0 = initial state
 *     Z0 = initial stack symbol (bottom marker)
 *     F  = accepting states
 *
 * Our implementation is deterministic (DPDA): at most one transition
 * applies at any time. This is simpler to implement and trace, and
 * sufficient for most practical parsing tasks.
 *
 * @module pda
 */

import { SmError, StateMachineError } from "./errors.js";
import { checkStateCount, checkSymbolCount } from "./limits.js";
import { NameBudget } from "./names.js";

import { SealedSet } from "./sealed-set.js";
import { push, toArray } from "./stack.js";
import type { Stack, StackNode } from "./stack.js";

/**
 * A single transition rule for a pushdown automaton.
 *
 * A PDA transition says: "If I am in state `source`, and I see input
 * `event` (or epsilon if null), and the top of my stack is `stackRead`,
 * then move to state `target` and replace the stack top with `stackPush`.
 *
 * Stack semantics:
 * - stackPush = []           -> pop the top (consume it)
 * - stackPush = [X]          -> replace top with X
 * - stackPush = [X, Y]       -> pop top, push X, then push Y (Y is new top)
 * - stackPush = [stackRead]  -> leave the stack unchanged
 *
 * @example
 * ```typescript
 * const t: PDATransition = {
 *   source: "q0", event: "(", stackRead: "$",
 *   target: "q0", stackPush: ["$", "("],
 * };
 * // "In q0, reading '(', with '$' on top: stay in q0, push '(' above '$'"
 * ```
 */
export interface PDATransition {
  readonly source: string;
  /** The input event, or null for epsilon transitions. */
  readonly event: string | null;
  /** What must be on top of the stack for this transition to fire. */
  readonly stackRead: string;
  readonly target: string;
  /** What to push onto the stack (replaces stackRead). */
  readonly stackPush: readonly string[];
}

/**
 * The most end-of-input moves one run may make (the ceiling of the Warrant
 * contract, `max_epsilon_steps`).
 */
export const MAX_EPSILON_STEPS = 65_536;

/**
 * The most symbols the stack may hold (`max_stack_depth` in the contract).
 */
export const MAX_STACK_DEPTH = 65_536;

/**
 * A rule would grow the stack past {@link MAX_STACK_DEPTH}. The contract calls
 * this STACK_LIMIT_EXCEEDED. The rule is not applied at all.
 */
export class StackLimitError extends StateMachineError {
  override name = "StackLimitError";

  constructor() {
    super(
      SmError.STACK_LIMIT_EXCEEDED,
      `STACK_LIMIT_EXCEEDED: the stack may hold at most ${MAX_STACK_DEPTH} symbols`,
    );
  }
}

/**
 * The end-of-input moves of a run do not finish.
 *
 * The contract calls this EPSILON_LIMIT_EXCEEDED. It is an error and never a
 * verdict: a machine that is still moving has neither accepted nor rejected.
 * The message is fixed and repeats nothing from the input.
 */
export class EpsilonLimitError extends StateMachineError {
  override name = "EpsilonLimitError";

  constructor(reason: string) {
    super(SmError.EPSILON_LIMIT_EXCEEDED, `EPSILON_LIMIT_EXCEEDED: ${reason}`);
  }
}

/**
 * One step in a PDA's execution trace.
 *
 * Captures the full state of the PDA at each transition: which rule
 * fired, what the stack looked like after the transition.
 */
export interface PDATraceEntry {
  readonly source: string;
  readonly event: string | null;
  readonly stackRead: string;
  readonly target: string;
  readonly stackPush: readonly string[];
  /**
   * Full stack contents after the transition (bottom to top).
   *
   * Not stored: each read builds a new frozen array from the shared stack
   * (stack.ts), so a long trace costs memory in proportion to its length, not
   * to its length times the stack depth. Keep the result if you need it twice.
   *
   * It is **not enumerable**: JSON.stringify, spreading and structuredClone
   * leave it out, because writing every stack of a long trace costs the square
   * of its length. To include it, ask for it:
   * `trace.map((e) => ({ ...e, stackAfter: e.stackAfter }))`.
   */
  readonly stackAfter: readonly string[];
}

/**
 * Deterministic Pushdown Automaton.
 *
 * A finite state machine with a stack, capable of recognizing
 * context-free languages (balanced parentheses, nested tags, a^n b^n).
 *
 * The PDA accepts by final state: it accepts if, after processing all
 * input, it is in an accepting state. (Some formulations accept by
 * empty stack instead; ours uses accepting states for consistency
 * with DFA/NFA.)
 *
 * @example
 * ```typescript
 * // PDA for balanced parentheses
 * const pda = new PushdownAutomaton(
 *   new Set(["q0", "accept"]),
 *   new Set(["(", ")"]),
 *   new Set(["(", "$"]),
 *   [
 *     { source: "q0", event: "(", stackRead: "$", target: "q0", stackPush: ["$", "("] },
 *     { source: "q0", event: "(", stackRead: "(", target: "q0", stackPush: ["(", "("] },
 *     { source: "q0", event: ")", stackRead: "(", target: "q0", stackPush: [] },
 *     { source: "q0", event: null, stackRead: "$", target: "accept", stackPush: [] },
 *   ],
 *   "q0",
 *   "$",
 *   new Set(["accept"]),
 * );
 * pda.accepts(["(", "(", ")", ")"]); // true
 * ```
 */
export class PushdownAutomaton {
  private readonly _states: ReadonlySet<string>;
  private readonly _inputAlphabet: ReadonlySet<string>;
  private readonly _stackAlphabet: ReadonlySet<string>;
  private readonly _transitions: readonly PDATransition[];
  private readonly _initial: string;
  private readonly _initialStackSymbol: string;
  private readonly _accepting: ReadonlySet<string>;

  /**
   * Index transitions for fast lookup by (state, event, stackTop), where the
   * event is null for epsilon transitions. See pdaTransitionKey.
   */
  private readonly _transitionIndex: Map<string, PDATransition>;

  /** Mutable execution state. */
  private _current: string;
  private _stack: Stack;
  private _trace: PDATraceEntry[];

  /**
   * Create a new PDA.
   *
   * @param states - Finite set of states.
   * @param inputAlphabet - Finite set of input symbols.
   * @param stackAlphabet - Finite set of stack symbols.
   * @param transitions - List of transition rules.
   * @param initial - Starting state.
   * @param initialStackSymbol - Symbol placed on the stack initially
   *   (typically '$' as a bottom-of-stack marker).
   * @param accepting - Set of accepting/final states.
   *
   * @throws Error if validation fails.
   */
  constructor(
    states: Set<string>,
    inputAlphabet: Set<string>,
    stackAlphabet: Set<string>,
    transitions: PDATransition[],
    initial: string,
    initialStackSymbol: string,
    accepting: Set<string>,
  ) {
    if (states.size === 0) {
      throw new StateMachineError(
        SmError.EMPTY_STATE_SET,
        "States set must be non-empty",
      );
    }
    checkStateCount(states.size);
    checkSymbolCount(inputAlphabet.size);
    checkSymbolCount(stackAlphabet.size);
    // Every name is checked, and all of them together are bounded (names.ts).
    const names = new NameBudget();
    names.declareAll("State", states);
    names.declareAll("Input symbol", inputAlphabet);
    names.declareAll("Stack symbol", stackAlphabet);
    if (!states.has(initial)) {
      throw new StateMachineError(
        SmError.UNKNOWN_STATE,
        "Initial state is not in the states set",
        initial,
      );
    }
    if (!stackAlphabet.has(initialStackSymbol)) {
      throw new StateMachineError(
        SmError.UNKNOWN_STACK_SYMBOL,
        "Initial stack symbol is not in the stack alphabet",
        initialStackSymbol,
      );
    }
    names.count(initial);
    names.count(initialStackSymbol);
    for (const s of accepting) {
      if (!states.has(s)) {
        throw new StateMachineError(
          SmError.UNKNOWN_STATE,
          "Accepting state is not in the states set",
          s,
        );
      }
      names.count(s);
    }

    this._states = new Set(states);
    this._inputAlphabet = new Set(inputAlphabet);
    this._stackAlphabet = new Set(stackAlphabet);
    // --- Copy, then validate the rules ---
    //
    // We copy each field by name first, and then check and keep *that* copy.
    // So the caller cannot edit a rule after it was checked, and what was
    // checked is what is stored. (A spread, {...t}, would not do: it skips
    // getters inherited from a class.)
    const rules: PDATransition[] = transitions.map((t) => ({
      source: t.source,
      event: t.event,
      stackRead: t.stackRead,
      target: t.target,
      stackPush: Object.freeze([...t.stackPush]),
    }));
    //
    // A rule that names something undeclared would take the machine out of its
    // own definition: currentState could leave `states`. The messages name the
    // rule by its position, not by the text it holds.
    rules.forEach((t, index) => {
      const refuse = (code: SmError, what: string, value: string): never => {
        throw new StateMachineError(code, `PDA rule ${index} ${what}`, value);
      };
      if (!states.has(t.source)) {
        refuse(SmError.UNKNOWN_STATE, "has a source state that is not in the states set", t.source);
      }
      if (!states.has(t.target)) {
        refuse(SmError.UNKNOWN_STATE, "has a target state that is not in the states set", t.target);
      }
      if (t.event !== null && !inputAlphabet.has(t.event)) {
        refuse(SmError.UNKNOWN_SYMBOL, "reads an input symbol that is not in the input alphabet", t.event);
      }
      if (!stackAlphabet.has(t.stackRead)) {
        refuse(SmError.UNKNOWN_STACK_SYMBOL, "reads a stack symbol that is not in the stack alphabet", t.stackRead);
      }
      names.count(t.source);
      names.count(t.event ?? "");
      names.count(t.stackRead);
      names.count(t.target);
      for (const symbol of t.stackPush) {
        if (!stackAlphabet.has(symbol)) {
          refuse(SmError.UNKNOWN_STACK_SYMBOL, "pushes a stack symbol that is not in the stack alphabet", symbol);
        }
        names.count(symbol);
      }
    });

    this._transitions = rules;
    this._initial = initial;
    this._initialStackSymbol = initialStackSymbol;
    this._accepting = new Set(accepting);

    // Index transitions for fast lookup: (state, event_or_null, stack_top)
    this._transitionIndex = new Map();
    for (const t of this._transitions) {
      const key = pdaTransitionKey(t.source, t.event, t.stackRead);
      if (this._transitionIndex.has(key)) {
        throw new StateMachineError(
          SmError.DUPLICATE_TRANSITION,
          "Duplicate transition: this PDA must be deterministic",
          t,
        );
      }
      this._transitionIndex.set(key, t);
    }

    // Mutable execution state
    this._current = initial;
    this._stack = push(null, initialStackSymbol);
    this._trace = [];
  }

  // === Properties ===

  /** The finite set of states. */
  get states(): ReadonlySet<string> {
    return new SealedSet(this._states);
  }

  /** The finite set of valid input symbols. */
  get inputAlphabet(): ReadonlySet<string> {
    return new SealedSet(this._inputAlphabet);
  }

  /** The finite set of valid stack symbols. */
  get stackAlphabet(): ReadonlySet<string> {
    return new SealedSet(this._stackAlphabet);
  }

  /** The current state. */
  get currentState(): string {
    return this._current;
  }

  /** Current stack contents (bottom to top) as a readonly array. */
  get stack(): readonly string[] {
    return toArray(this._stack);
  }

  /** The top of the stack, or null if empty. */
  get stackTop(): string | null {
    return this._stack === null ? null : this._stack.symbol;
  }

  /** The execution trace. Returns a copy. */
  get trace(): PDATraceEntry[] {
    return [...this._trace];
  }

  // === Processing ===
  //
  // Input symbols must really be strings. The rule index is written as JSON,
  // where undefined, NaN and Infinity all come out as `null` -- the mark for
  // an end-of-input rule. Without this check, accepts([undefined]) would fire
  // one.

  /**
   * Find a matching transition for the current state and stack top.
   *
   * Looks for a transition matching (current_state, event, stack_top).
   * Returns undefined if no transition exists.
   */
  private findTransition(event: string | null): PDATransition | undefined {
    return this.ruleFor(this._current, event, this._stack);
  }

  /** The rule for a state, an event and a stack, if there is one. */
  private ruleFor(
    state: string,
    event: string | null,
    stack: Stack,
  ): PDATransition | undefined {
    if (stack === null) {
      return undefined;
    }
    return this._transitionIndex.get(
      pdaTransitionKey(state, event, stack.symbol),
    );
  }

  /**
   * Apply a transition: change state and modify the stack.
   */
  private applyTransition(transition: PDATransition): void {
    // Work out the new stack first: if it is refused, nothing has changed.
    // A rule is only ever found for a stack that has a top.
    this._stack = afterRule(this._stack!, transition);

    // Record the trace
    this._trace.push(traceEntry(transition, this._stack));

    // Change state
    this._current = transition.target;
  }

  // === End-of-input moves ===
  //
  // Epsilon rules consume no input, so nothing outside the machine forces them
  // to stop. Because the PDA is deterministic, we can tell *exactly* when they
  // never will. A rule is chosen by (state, top of stack) alone. So suppose we
  // meet the same pair twice, and in between the stack was never shorter than
  // it was the first time:
  //
  //     first visit      [ ... untouched ... | X ]            state q
  //     later visit      [ ... untouched ... | ... | X ]      state q
  //
  // Nothing below that first X was ever read, so the moves that led from the
  // first visit to the second will repeat for ever -- with the same stack (a
  // plain loop) or a taller one (a loop that pushes). And every endless run
  // contains such a pair, so no divergence escapes.
  //
  // If the stack did become shorter in between, the pair is forgotten: the
  // machine may see it again while working its way down, which is progress.
  //
  // A run can also be finite but astronomically long (each symbol expanding
  // into many others), so there is a budget as well: MAX_EPSILON_STEPS.

  /**
   * Work out the end-of-input moves from a configuration, without touching
   * this machine.
   *
   * @param state - The state to start from.
   * @param stack - The stack to start from. Stacks never change, so this needs
   *   no copy.
   * @returns The final state and the rules fired, in order.
   * @throws EpsilonLimitError if the moves never finish or exceed the budget.
   * @throws StackLimitError if the moves grow the stack past its limit.
   */
  private planEpsilon(
    state: string,
    stack: Stack,
  ): { state: string; rules: PDATransition[] } {
    const rules: PDATransition[] = [];
    // Pairs that could still prove a loop, with heights that never decrease.
    const open: Array<{ height: number; pair: string }> = [];
    const openPairs = new Set<string>();

    while (stack !== null) {
      const rule = this.ruleFor(state, null, stack);
      if (rule === undefined) {
        break;
      }
      // The stack dropped below these visits, so they prove nothing now.
      while (open.length > 0 && open[open.length - 1].height > stack.height) {
        openPairs.delete(open.pop()!.pair);
      }
      const pair = JSON.stringify([state, stack.symbol]);
      if (openPairs.has(pair)) {
        throw new EpsilonLimitError("the end-of-input moves form a loop");
      }
      if (rules.length === MAX_EPSILON_STEPS) {
        throw new EpsilonLimitError("too many end-of-input moves");
      }
      open.push({ height: stack.height, pair });
      openPairs.add(pair);

      stack = afterRule(stack, rule);
      state = rule.target;
      rules.push(rule);
    }

    return { state, rules };
  }

  /**
   * Process one input symbol.
   *
   * First checks for a transition on the given event. If none exists,
   * throws an error.
   *
   * @param event - An input symbol.
   * @returns The new current state.
   * @throws Error if no transition matches.
   * @throws StackLimitError if the rule would make the stack too deep.
   */
  process(event: string): string {
    assertInputSymbols([event]);
    const t = this.findTransition(event);
    if (t === undefined) {
      throw new StateMachineError(
        SmError.NO_TRANSITION,
        "No transition for the current state, input and stack top",
        event,
      );
    }
    this.applyTransition(t);
    return this._current;
  }

  /**
   * Process a sequence of inputs and return the trace.
   *
   * After processing all inputs, tries epsilon transitions until
   * none are available (this handles acceptance transitions that
   * fire at end-of-input).
   *
   * The end-of-input moves are worked out in full before any is applied, so
   * if they never finish the machine is left as it was after the last input
   * symbol.
   *
   * @param events - List of input symbols.
   * @returns The trace entries generated during processing.
   * @throws Error if a symbol has no rule.
   * @throws EpsilonLimitError if the end-of-input moves do not finish.
   * @throws StackLimitError if the stack would get too deep.
   */
  processSequence(events: string[]): PDATraceEntry[] {
    // Check every symbol before any is applied.
    const symbols = [...events];
    assertInputSymbols(symbols);
    const traceStart = this._trace.length;
    for (const event of symbols) {
      this.process(event);
    }
    // Epsilon transitions at end of input
    for (const rule of this.planEpsilon(this._current, this._stack).rules) {
      this.applyTransition(rule);
    }
    return this._trace.slice(traceStart);
  }

  /**
   * Check if the PDA accepts the input sequence.
   *
   * Processes all inputs, then tries epsilon transitions until none
   * are available. Returns true if the final state is accepting.
   *
   * Does NOT modify this PDA's state — runs on a copy.
   *
   * @param events - List of input symbols.
   * @returns True if the PDA accepts.
   * @throws EpsilonLimitError if the end-of-input moves do not finish. The
   *   same rule as processSequence: there is no verdict for such a run.
   */
  accepts(events: string[]): boolean {
    // Simulate on local variables; this machine is not touched.
    let state = this._initial;
    let stack: Stack = push(null, this._initialStackSymbol);
    const symbols = [...events];
    assertInputSymbols(symbols);

    for (const event of symbols) {
      const t = this.ruleFor(state, event, stack);
      if (t === undefined) {
        return false;
      }
      stack = afterRule(stack!, t);
      state = t.target;
    }

    // Epsilon transitions at end of input, by the same planner
    state = this.planEpsilon(state, stack).state;

    return this._accepting.has(state);
  }

  /**
   * Reset to initial state with initial stack.
   */
  reset(): void {
    this._current = this._initial;
    this._stack = push(null, this._initialStackSymbol);
    this._trace = [];
  }
}

/**
 * The stack after a rule: the top is popped, then `stackPush` is pushed in
 * order (the first element goes deepest). The depth is judged before anything
 * is pushed.
 */
function afterRule(stack: StackNode, rule: PDATransition): Stack {
  if (stack.height - 1 + rule.stackPush.length > MAX_STACK_DEPTH) {
    throw new StackLimitError();
  }
  let result = stack.below;
  for (const symbol of rule.stackPush) {
    result = push(result, symbol);
  }
  return result;
}

/** The trace record of one step. See {@link PDATraceEntry.stackAfter}. */
function traceEntry(rule: PDATransition, after: Stack): PDATraceEntry {
  const entry = {
    source: rule.source,
    event: rule.event,
    stackRead: rule.stackRead,
    target: rule.target,
    // The machine's own frozen copy of the rule's list, shared by every entry.
    stackPush: rule.stackPush,
  };
  // Not enumerable, so that printing a trace does not build every stack.
  Object.defineProperty(entry, "stackAfter", {
    enumerable: false,
    get: () => Object.freeze(toArray(after)),
  });
  return Object.freeze(entry) as PDATraceEntry;
}

/**
 * Refuse input that is not text. The message is fixed: it does not repeat the
 * value.
 */
function assertInputSymbols(events: readonly unknown[]): void {
  for (const event of events) {
    if (typeof event !== "string") {
      throw new StateMachineError(
        SmError.INVALID_NAME,
        "Input symbols must be strings",
        event,
      );
    }
  }
}

/**
 * Create a lookup key for the PDA transition index.
 *
 * The three parts are written as a JSON array. That keeps them apart whatever
 * characters they hold, and writes "no event" as `null` without quotes, which
 * no input string can produce (a string is always written with quotes):
 *
 *     ["q",null,"$"]      the end-of-input rule
 *     ["q","null","$"]    a rule reading the four letters n-u-l-l
 *
 * @param state - The current state
 * @param event - The input event (null for epsilon)
 * @param stackTop - The top of the stack
 * @returns An encoded key string
 */
function pdaTransitionKey(
  state: string,
  event: string | null,
  stackTop: string,
): string {
  return JSON.stringify([state, event, stackTop]);
}
