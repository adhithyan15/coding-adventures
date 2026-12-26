/**
 * Deterministic Finite Automaton (DFA) — the workhorse of state machines.
 *
 * === What is a DFA? ===
 *
 * A DFA is the simplest kind of state machine. It has a fixed set of states,
 * reads input symbols one at a time, and follows exactly one transition for
 * each (state, input) pair. There is no ambiguity, no guessing, no backtracking.
 *
 * Formally, a DFA is a 5-tuple (Q, Sigma, delta, q0, F):
 *
 *     Q  = a finite set of states
 *     Sigma = a finite set of input symbols (the "alphabet")
 *     delta = a transition function: Q x Sigma -> Q
 *     q0 = the initial state (q0 in Q)
 *     F  = a set of accepting/final states (F is a subset of Q)
 *
 * === Why "deterministic"? ===
 *
 * "Deterministic" means there is exactly ONE next state for every (state, input)
 * combination. Given the same starting state and the same input sequence, a DFA
 * always follows the same path and reaches the same final state. This makes DFAs
 * predictable, efficient, and easy to implement in hardware — which is why they
 * appear everywhere from CPU branch predictors to network protocol handlers.
 *
 * === Example: a turnstile ===
 *
 * A turnstile at a subway station has two states: locked and unlocked.
 * Insert a coin -> it unlocks. Push the arm -> it locks.
 *
 *     States:      {locked, unlocked}
 *     Alphabet:    {coin, push}
 *     Transitions: (locked, coin) -> unlocked
 *                  (locked, push) -> locked
 *                  (unlocked, coin) -> unlocked
 *                  (unlocked, push) -> locked
 *     Initial:     locked
 *     Accepting:   {unlocked}
 *
 * This DFA answers the question: "after this sequence of coin/push events,
 * is the turnstile unlocked?"
 *
 * === Connection to existing code ===
 *
 * The 2-bit branch predictor in the branch-predictor package (D02) is a DFA:
 *
 *     States:      {SNT, WNT, WT, ST}  (strongly/weakly not-taken/taken)
 *     Alphabet:    {taken, not_taken}
 *     Transitions: defined by the saturating counter logic
 *     Initial:     WNT
 *     Accepting:   {WT, ST}  (states that predict "taken")
 *
 * @module dfa
 */

import { Graph } from "@coding-adventures/directed-graph";
import { SmError, StateMachineError } from "./errors.js";
import { checkStateCount, checkSymbolCount, MAX_STATES, MAX_SYMBOLS } from "./limits.js";
import { compareUtf8, NameBudget } from "./names.js";
import {
  dotQuote,
  escapeControls,
  MAX_RENDER_BYTES,
  MAX_TABLE_CELLS,
  Rendering,
  startNodeId,
  tooLarge,
} from "./render.js";
import { SealedSet } from "./sealed-set.js";
import type { Action, TransitionRecord } from "./types.js";
import { splitTransitionKey, transitionKey } from "./types.js";

/** The most names or pairs one warning of {@link DFA.validate} lists. */
export const MAX_LISTED_WARNING_ITEMS = 100;

/**
 * What the other algorithms of this package may ask a DFA.
 *
 * They read the machine's own data, not the copies the public getters hand
 * out, and get answers rather than the sets themselves. Not exported from the
 * package's index.
 */
export interface DfaReading {
  readonly stateCount: number;
  readonly symbolCount: number;
  /** The alphabet, as a new array. */
  symbols(): string[];
  isAccepting(state: string): boolean;
  /** Where the rule for (state, symbol) leads, if there is one. */
  target(state: string, symbol: string): string | undefined;
}

/** Read `dfa`; see {@link DfaReading}. Set up by the class below. */
export let readDfa: (dfa: DFA) => DfaReading;

/**
 * Deterministic Finite Automaton.
 *
 * A DFA is always in exactly one state. Each input causes exactly one
 * transition. If no transition is defined for the current (state, input)
 * pair, processing that input throws an error.
 *
 * All transitions are traced via TransitionRecord objects, providing
 * complete execution history for debugging and visualization.
 *
 * @example
 * ```typescript
 * const turnstile = new DFA(
 *   new Set(["locked", "unlocked"]),
 *   new Set(["coin", "push"]),
 *   new Map([
 *     ["locked\0coin", "unlocked"],
 *     ["locked\0push", "locked"],
 *     ["unlocked\0coin", "unlocked"],
 *     ["unlocked\0push", "locked"],
 *   ]),
 *   "locked",
 *   new Set(["unlocked"]),
 * );
 * turnstile.process("coin"); // "unlocked"
 * turnstile.accepts(["coin", "push", "coin"]); // true
 * ```
 */
/**
 * The items of `items`, read one at a time. After each, `check(count)` runs;
 * it throws the limit's error once the count passes the limit, so nothing
 * past one item beyond the limit is ever read.
 */
function copyBounded<T>(items: Iterable<T>, check: (count: number) => void): T[] {
  const out: T[] = [];
  for (const item of items) {
    out.push(item);
    check(out.length);
  }
  return out;
}

export class DFA {
  static {
    readDfa = (dfa) => ({
      stateCount: dfa._states.size,
      symbolCount: dfa._alphabet.size,
      symbols: () => [...dfa._alphabet],
      isAccepting: (state) => dfa._accepting.has(state),
      target: (state, symbol) =>
        dfa._transitions.get(transitionKey(state, symbol)),
    });
  }

  // === Internal State ===
  //
  // We store the 5-tuple as private readonly fields, plus mutable
  // execution state (_current and _trace). The readonly fields use
  // ReadonlySet to prevent mutation of the DFA's definition.

  private readonly _states: ReadonlySet<string>;
  private readonly _alphabet: ReadonlySet<string>;
  private readonly _transitions: Map<string, string>;
  private readonly _initial: string;
  private readonly _accepting: ReadonlySet<string>;
  // An action is kept with the name it had at construction, or null if it had
  // none. The name is what the trace records -- never the function itself.
  private readonly _actions: Map<
    string,
    { readonly run: Action; readonly name: string | null }
  >;

  private readonly _definitionBytes: number;

  // --- Internal graph representation ---
  //
  // We maintain a directed graph alongside the _transitions Map.
  // The Map provides O(1) lookups for process() (the hot path).
  // The graph provides structural queries like reachableStates() via
  // transitiveClosure, avoiding the need for hand-rolled BFS.
  //
  // The graph never sees a state's NAME. State i (in the order the states
  // were given) is the node "s<i>", and each transition (source, event) ->
  // target is an edge from source's node to target's node. Two reasons:
  //
  //   * a state name may hold characters the graph's contract refuses in a
  //     node name (control characters, for one), and need not fit its
  //     length limit; an index always fits;
  //   * reachability does not depend on events, so they are not stored.
  //
  //     states:  ["locked", "unlocked"]      graph:  s0 ──▶ s1
  //     locked --coin--> unlocked                     s1 ──▶ s0
  //     unlocked --push--> locked
  //
  // Each state has at most MAX_SYMBOLS outgoing transitions, so the graph
  // holds at most MAX_STATES x MAX_SYMBOLS edges, and its limits are set to
  // exactly that.
  private readonly _graph: Graph;
  /** The states in the order given; state i is the graph's node "s<i>". */
  private readonly _stateOrder: readonly string[];

  /** The state the machine is currently in. */
  private _current: string;
  /** The execution trace — a list of all transitions taken so far. */
  private _trace: TransitionRecord[];

  // === Construction ===
  //
  // We validate all inputs eagerly in the constructor so that errors are
  // caught at definition time, not at runtime when the machine processes
  // its first input. This is the "fail fast" principle.

  /**
   * Create a new DFA.
   *
   * @param states - The finite set of states. Must be non-empty.
   * @param alphabet - The finite set of input symbols. Must be non-empty.
   * @param transitions - Map from encoded (state, event) keys to target state.
   *   Use {@link transitionKey} to create keys: `transitionKey("locked", "coin")`.
   *   Every target must be in `states`. Not every (state, event) pair needs a
   *   transition -- missing transitions cause errors at processing time.
   * @param initial - The starting state. Must be in `states`.
   * @param accepting - The set of accepting/final states. Must be a subset
   *   of `states`. Can be empty (the machine never accepts).
   * @param actions - Optional map from encoded (state, event) keys to a callback
   *   function that fires when that transition occurs.
   *
   * @throws Error if any validation check fails.
   */
  constructor(
    states: Set<string>,
    alphabet: Set<string>,
    transitions: Map<string, string>,
    initial: string,
    accepting: Set<string>,
    actions?: Map<string, Action>,
  ) {
    // --- Copy first, then validate the copies ---
    //
    // The caller's collections are read exactly once, here. Everything below
    // -- validation, the stored fields and the graph -- uses these copies, so
    // a Set or Map subclass whose iterator answers differently each time
    // cannot slip an unchecked state or transition past validation (CWE-367).
    //
    // Each copy is BOUNDED: it stops one item past its limit, so an endless
    // or enormous iterator is refused with the limit's error instead of being
    // read until memory runs out.
    const maxTransitions = MAX_STATES * MAX_SYMBOLS;
    const checkTransitionCount = (count: number): void => {
      if (count > maxTransitions) {
        throw new StateMachineError(
          SmError.TRANSITION_LIMIT_EXCEEDED,
          `A machine may have at most ${maxTransitions} transitions here`,
          count,
        );
      }
    };
    const checkStates = (count: number): void => checkStateCount(count);
    const checkSymbols = (count: number): void => checkSymbolCount(count);
    states = new Set(copyBounded(states, checkStates));
    alphabet = new Set(copyBounded(alphabet, checkSymbols));
    transitions = new Map(copyBounded(transitions, checkTransitionCount));
    // A key or target that is not a string could answer `split` differently
    // each time it is asked (a review showed one validated as a -> b and
    // stored as c -> b), so only strings are taken.
    for (const [key, target] of transitions) {
      if (typeof key !== "string" || typeof target !== "string") {
        throw new StateMachineError(SmError.INVALID_NAME, "A transition key and target must be strings");
      }
    }
    accepting = new Set(copyBounded(accepting, checkStates));
    actions = actions === undefined ? undefined : new Map(copyBounded(actions, checkTransitionCount));

    // --- Validate states ---
    if (states.size === 0) {
      throw new StateMachineError(
        SmError.EMPTY_STATE_SET,
        "States set must be non-empty",
      );
    }

    // --- Validate counts ---
    checkStateCount(states.size);
    checkSymbolCount(alphabet.size);

    // --- Validate names and their sizes ---
    //
    // `names` counts every occurrence of a name in the definition. A later
    // reference is counted once it is known to be a declared name.
    const names = new NameBudget();
    names.declareAll("State", states);
    names.declareAll("Alphabet symbol", alphabet);

    // --- Validate initial state ---
    if (!states.has(initial)) {
      throw new StateMachineError(
        SmError.UNKNOWN_STATE,
        "Initial state is not in the states set",
        initial,
      );
    }

    names.count(initial);

    // --- Validate accepting states ---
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

    // --- Validate transitions ---
    //
    // Every transition must go FROM a known state ON a known event
    // TO a known state. We check all three.
    for (const [key, target] of transitions) {
      const [source, event] = splitTransitionKey(key);

      if (!states.has(source)) {
        throw new StateMachineError(
          SmError.UNKNOWN_STATE,
          "Transition source is not in the states set",
          source,
        );
      }
      if (!alphabet.has(event)) {
        throw new StateMachineError(
          SmError.UNKNOWN_SYMBOL,
          "Transition event is not in the alphabet",
          event,
        );
      }
      if (!states.has(target)) {
        throw new StateMachineError(
          SmError.UNKNOWN_STATE,
          "Transition target is not in the states set",
          target,
        );
      }
      names.count(source);
      names.count(event);
      names.count(target);
    }

    // --- Validate actions ---
    if (actions) {
      for (const key of actions.keys()) {
        if (!transitions.has(key)) {
          throw new StateMachineError(
            SmError.NO_TRANSITION,
            "Action defined for a pair that has no transition",
            splitTransitionKey(key),
          );
        }
      }
    }

    // --- Store the 5-tuple + extras ---
    this._states = states;
    this._alphabet = alphabet;
    this._transitions = transitions;
    this._initial = initial;
    this._accepting = accepting;
    this._actions = new Map(
      [...(actions ?? [])].map(([key, run]) => {
        // Read the name once: a function's name can be redefined later.
        const given: unknown = run.name;
        let name: string | null = null;
        if (typeof given === "string" && given !== "") {
          names.declare("Action", given);
          name = given;
        }
        return [key, { run, name }] as const;
      }),
    );
    this._definitionBytes = names.bytes;

    // --- Build internal graph representation ---
    //
    // We build a LabeledDirectedGraph from states and transitions so that
    // structural queries like reachableStates() can delegate to the graph's
    // transitiveClosure algorithm instead of hand-rolling BFS.
    this._stateOrder = Object.freeze([...states]);
    const node = new Map(this._stateOrder.map((state, i) => [state, `s${i}`] as const));
    this._graph = new Graph({
      allowSelfLoops: true,
      limits: { maxNodes: MAX_STATES, maxEdges: MAX_STATES * MAX_SYMBOLS },
    });
    for (const id of node.values()) {
      this._graph.addNode(id);
    }
    for (const [key, target] of transitions) {
      const [source] = splitTransitionKey(key);
      this._graph.addEdge(node.get(source) as string, node.get(target) as string);
    }

    // --- Mutable execution state ---
    this._current = initial;
    this._trace = [];
  }

  // === Properties ===

  /** The UTF-8 bytes of every name occurrence in this machine's definition. */
  get definitionBytes(): number {
    return this._definitionBytes;
  }

  /** The finite set of states. */
  get states(): ReadonlySet<string> {
    return new SealedSet(this._states);
  }

  /** The finite set of input symbols. */
  get alphabet(): ReadonlySet<string> {
    return new SealedSet(this._alphabet);
  }

  /**
   * The transition function as a new Map (copy).
   *
   * Returns a copy so callers cannot mutate the internal transitions.
   */
  get transitions(): Map<string, string> {
    return new Map(this._transitions);
  }

  /** The initial state. */
  get initial(): string {
    return this._initial;
  }

  /** The set of accepting/final states. */
  get accepting(): ReadonlySet<string> {
    return new SealedSet(this._accepting);
  }

  /** The state the machine is currently in. */
  get currentState(): string {
    return this._current;
  }

  /**
   * The execution trace — a list of all transitions taken so far.
   *
   * Returns a copy so callers cannot mutate the internal trace.
   */
  get trace(): TransitionRecord[] {
    return [...this._trace];
  }

  // === Processing ===

  /**
   * Process a single input event and return the new state.
   *
   * Looks up the transition for (currentState, event), moves to the
   * target state, executes the action (if defined), logs a
   * TransitionRecord, and returns the new current state.
   *
   * @param event - An input symbol from the alphabet.
   * @returns The new current state after the transition.
   * @throws Error if the event is not in the alphabet, or if no
   *   transition is defined for (currentState, event).
   *
   * @example
   * ```typescript
   * const m = new DFA(
   *   new Set(["a","b"]), new Set(["x"]),
   *   new Map([["a\0x","b"], ["b\0x","a"]]),
   *   "a", new Set(["b"]),
   * );
   * m.process("x"); // "b"
   * m.currentState;  // "b"
   * ```
   */
  process(event: string): string {
    // Validate the event
    if (!this._alphabet.has(event)) {
      throw new StateMachineError(
        SmError.UNKNOWN_SYMBOL,
        "Event is not in the alphabet",
        event,
      );
    }

    // Look up the transition
    const key = transitionKey(this._current, event);
    const target = this._transitions.get(key);
    if (target === undefined) {
      throw new StateMachineError(
        SmError.NO_TRANSITION,
        "No transition defined for the current state and event",
        event,
      );
    }

    // Execute the action if one exists
    let actionName: string | null = null;
    const action = this._actions.get(key);
    if (action) {
      action.run(this._current, event, target);
      actionName = action.name;
    }

    // Log the transition
    const record: TransitionRecord = Object.freeze({
      source: this._current,
      event,
      target,
      actionName,
    });
    this._trace.push(record);

    // Move to the new state
    this._current = target;
    return target;
  }

  /**
   * Process a sequence of inputs and return the trace.
   *
   * Each input is processed in order. The full trace of transitions
   * is returned. The machine's state is updated after each input.
   *
   * @param events - A list of input symbols.
   * @returns A list of TransitionRecord objects, one per input.
   *
   * @example
   * ```typescript
   * const trace = m.processSequence(["x", "x", "x"]);
   * trace.map(t => [t.source, t.target]);
   * // [["a", "b"], ["b", "a"], ["a", "b"]]
   * ```
   */
  processSequence(events: string[]): TransitionRecord[] {
    const traceStart = this._trace.length;
    for (const event of events) {
      this.process(event);
    }
    return this._trace.slice(traceStart);
  }

  /**
   * Check if the machine accepts the input sequence.
   *
   * Processes the entire sequence and returns true if the machine
   * ends in an accepting state.
   *
   * IMPORTANT: This method does NOT modify the machine's current state
   * or trace. It runs on a fresh simulation starting from the initial state.
   *
   * @param events - A list of input symbols.
   * @returns True if the machine ends in an accepting state after
   *   processing all inputs, false otherwise.
   *
   * @example
   * ```typescript
   * turnstile.accepts(["coin"]);            // true
   * turnstile.accepts(["coin", "push"]);    // false
   * turnstile.accepts([]);                  // false (initial is not accepting)
   * ```
   */
  accepts(events: string[]): boolean {
    // Run on a copy so we don't modify this machine's state
    let state = this._initial;
    for (const event of events) {
      if (!this._alphabet.has(event)) {
        throw new StateMachineError(
          SmError.UNKNOWN_SYMBOL,
          "Event is not in the alphabet",
          event,
        );
      }
      const key = transitionKey(state, event);
      const target = this._transitions.get(key);
      if (target === undefined) {
        return false;
      }
      state = target;
    }
    return this._accepting.has(state);
  }

  /**
   * Reset the machine to its initial state and clear the trace.
   *
   * After reset, the machine is in the same state as when it was
   * first constructed — as if no inputs had ever been processed.
   */
  reset(): void {
    this._current = this._initial;
    this._trace = [];
  }

  // === Introspection ===
  //
  // These methods analyze the structure of the DFA itself, not its
  // execution. They answer questions like "is the DFA well-formed?"
  // and "which states can actually be reached?"

  /**
   * Return the set of states reachable from the initial state.
   *
   * Delegates to the internal LabeledDirectedGraph's transitiveClosure,
   * which performs a BFS over the transition graph. A state is reachable
   * if there exists any sequence of inputs that leads from the initial
   * state to that state.
   *
   * States that are defined but not reachable are "dead weight" —
   * they can never be entered and can be safely removed during
   * minimization.
   *
   * @returns A Set of reachable state names.
   */
  reachableStates(): Set<string> {
    // transitiveClosure returns all nodes reachable FROM the initial
    // state (not including the initial state itself), so we union it
    // with {initial} to get the full set of reachable states.
    const start = `s${this._stateOrder.indexOf(this._initial)}`;
    const reached = this._graph.transitiveClosure(start);
    reached.add(start);
    // Back from nodes to names, in the order the states were given.
    return new Set(this._stateOrder.filter((_, i) => reached.has(`s${i}`)));
  }

  /**
   * Check if a transition is defined for every (state, input) pair.
   *
   * A complete DFA never gets "stuck" — every state handles every
   * input. Textbook DFAs are usually complete (missing transitions
   * go to an explicit "dead" or "trap" state). Practical DFAs often
   * omit transitions to save space, treating missing transitions as
   * errors.
   *
   * @returns True if every (state, event) pair has a defined transition.
   */
  isComplete(): boolean {
    for (const state of this._states) {
      for (const event of this._alphabet) {
        if (!this._transitions.has(transitionKey(state, event))) {
          return false;
        }
      }
    }
    return true;
  }

  /**
   * Check for common issues and return a list of warnings.
   *
   * Checks performed:
   * - Unreachable states (defined but never entered)
   * - Missing transitions (incomplete DFA)
   * - Accepting states that are unreachable
   *
   * A warning lists at most MAX_LISTED_WARNING_ITEMS names or pairs and then
   * says how many more there are: a machine can lack a million rules. Names
   * are escaped as in {@link toAscii}, so a warning stays on one line.
   *
   * @returns A list of warning messages. Empty if no issues found.
   */
  validate(): string[] {
    const warnings: string[] = [];
    // `total` items, of which the first few are written out.
    const listed = (shown: string[], total: number): string =>
      total > shown.length
        ? `${shown.join(", ")}, ... and ${total - shown.length} more`
        : shown.join(", ");
    const names = (states: string[]): string =>
      listed(
        states
          .sort(compareUtf8)
          .slice(0, MAX_LISTED_WARNING_ITEMS)
          .map(escapeControls),
        states.length,
      );

    // Check for unreachable states
    const reachable = this.reachableStates();
    const unreachable = [...this._states].filter((s) => !reachable.has(s));
    if (unreachable.length > 0) {
      warnings.push(`Unreachable states: [${names(unreachable)}]`);
    }

    // Check for unreachable accepting states
    const unreachableAccepting = [...this._accepting].filter(
      (s) => !reachable.has(s),
    );
    if (unreachableAccepting.length > 0) {
      warnings.push(
        `Unreachable accepting states: [${names(unreachableAccepting)}]`,
      );
    }

    // Check for missing transitions. Every rule is for a declared pair, so
    // the number missing needs no search; only the listed ones do.
    const total =
      this._states.size * this._alphabet.size - this._transitions.size;
    if (total > 0) {
      const wanted = Math.min(total, MAX_LISTED_WARNING_ITEMS);
      const shown: string[] = [];
      const events = [...this._alphabet].sort(compareUtf8);
      for (const state of [...this._states].sort(compareUtf8)) {
        for (const event of events) {
          if (
            shown.length < wanted &&
            !this._transitions.has(transitionKey(state, event))
          ) {
            shown.push(`(${escapeControls(state)}, ${escapeControls(event)})`);
          }
        }
        if (shown.length === wanted) {
          break;
        }
      }
      warnings.push(`Missing transitions: ${listed(shown, total)}`);
    }

    return warnings;
  }

  // === Visualization ===

  /**
   * Return a Graphviz DOT representation of this DFA.
   *
   * Accepting states are drawn as double circles (doublecircle shape).
   * The initial state has an invisible node pointing to it (the
   * standard convention for marking the start state in automata diagrams).
   *
   * The output can be rendered with:
   *     dot -Tpng machine.dot -o machine.png
   *
   * @returns A string in DOT format.
   */
  toDot(): string {
    const lines = new Rendering();
    lines.push("digraph DFA {");
    lines.push("    rankdir=LR;");
    lines.push("");

    // Invisible start node pointing to initial state
    const start = startNodeId(this._states);
    lines.push(`    ${start} [shape=point, width=0.2];`);
    lines.push(`    ${start} -> ${dotQuote(this._initial)};`);
    lines.push("");

    // Accepting states get double circles
    for (const state of [...this._states].sort(compareUtf8)) {
      const shape = this._accepting.has(state) ? "doublecircle" : "circle";
      lines.push(`    ${dotQuote(state)} [shape=${shape}];`);
    }
    lines.push("");

    // Transitions as labeled edges
    // Group transitions with same source and target to combine labels
    const edgeLabels = new Map<string, string[]>();
    const sortedEntries = [...this._transitions.entries()].sort(
      ([a], [b]) => compareUtf8(a, b),
    );

    for (const [key, target] of sortedEntries) {
      const [source, event] = splitTransitionKey(key);
      const edgeKey = `${source}\0${target}`;
      if (!edgeLabels.has(edgeKey)) {
        edgeLabels.set(edgeKey, []);
      }
      edgeLabels.get(edgeKey)!.push(event);
    }

    const sortedEdges = [...edgeLabels.entries()].sort(
      ([a], [b]) => compareUtf8(a, b),
    );
    for (const [edgeKey, labels] of sortedEdges) {
      const sep = edgeKey.indexOf("\0");
      const source = edgeKey.substring(0, sep);
      const target = edgeKey.substring(sep + 1);
      const label = labels.sort(compareUtf8).join(", ");
      lines.push(
        `    ${dotQuote(source)} -> ${dotQuote(target)} [label=${dotQuote(label)}];`,
      );
    }

    lines.push("}");
    return lines.toString();
  }

  /**
   * Return an ASCII transition table.
   *
   * Accepting states are marked with (*). The initial state is
   * marked with (>).
   *
   * @example
   * ```
   *           | coin     | push
   * ---------+----------+----------
   * locked   | unlocked | locked
   * unlocked | unlocked | locked
   * ```
   *
   * Characters that could forge or disguise a row are shown as \\x escapes,
   * and a backslash as two, so an escape is never confused with literal text.
   *
   * @returns A formatted ASCII table string.
   * @throws StateMachineError TABLE_LIMIT_EXCEEDED over MAX_TABLE_CELLS cells
   *   or MAX_RENDER_BYTES of output.
   */
  toAscii(): string {
    this.refuseHugeTable();
    const sortedEvents = [...this._alphabet].sort(compareUtf8);
    const sortedStates = [...this._states].sort(compareUtf8);
    const shown = sortedEvents.map(escapeControls);

    // Calculate column widths. The loops add up one value at a time: spreading
    // every cell into Math.max overflows the call stack on a large table.
    let stateWidth = 0;
    for (const s of sortedStates) {
      stateWidth = Math.max(stateWidth, escapeControls(s).length + 4); // +4 for markers
    }
    let eventWidth = 5; // minimum column width
    for (const e of shown) {
      eventWidth = Math.max(eventWidth, e.length);
    }
    for (const target of this._transitions.values()) {
      eventWidth = Math.max(eventWidth, escapeControls(target).length);
    }

    // Padding makes every line as wide as the widest, so judge the size of the
    // result before building any of it. A character is at least one byte.
    const lineWidth = stateWidth + 1 + sortedEvents.length * (eventWidth + 3);
    if (lineWidth * (sortedStates.length + 2) > MAX_RENDER_BYTES) {
      tooLarge();
    }

    // Header row
    let header = " ".repeat(stateWidth) + "\u2502";
    for (const event of shown) {
      header += ` ${event.padEnd(eventWidth)} \u2502`;
    }
    const lines = new Rendering();
    lines.push(header);

    // Separator
    let sep = "\u2500".repeat(stateWidth) + "\u253C";
    for (let i = 0; i < sortedEvents.length; i++) {
      sep += "\u2500".repeat(eventWidth + 2);
      if (i < sortedEvents.length - 1) {
        sep += "\u253C";
      }
    }
    lines.push(sep);

    // Data rows
    for (const state of sortedStates) {
      let markers = "";
      if (state === this._initial) {
        markers += ">";
      }
      if (this._accepting.has(state)) {
        markers += "*";
      }
      const name = escapeControls(state);
      const label = markers ? `${markers} ${name}` : `  ${name}`;

      let row = `${label.padEnd(stateWidth)}\u2502`;
      for (const event of sortedEvents) {
        const target = this._transitions.get(transitionKey(state, event)) ?? "\u2014";
        row += ` ${escapeControls(target).padEnd(eventWidth)} \u2502`;
      }
      lines.push(row);
    }

    return lines.toString();
  }

  /** A table has one cell per state and symbol; refuse one that is too big. */
  private refuseHugeTable(): void {
    if (this._states.size * this._alphabet.size > MAX_TABLE_CELLS) {
      tooLarge();
    }
  }

  /**
   * Return the transition table as a list of rows.
   *
   * First row is the header: ["State", event1, event2, ...].
   * Subsequent rows: [state_name, target1, target2, ...].
   * Missing transitions are represented as "\u2014".
   *
   * @returns A list of string arrays, suitable for formatting or export.
   * @throws StateMachineError TABLE_LIMIT_EXCEEDED over MAX_TABLE_CELLS cells.
   */
  toTable(): string[][] {
    this.refuseHugeTable();
    const sortedEvents = [...this._alphabet].sort(compareUtf8);
    const sortedStates = [...this._states].sort(compareUtf8);

    const rows: string[][] = [];
    rows.push(["State", ...sortedEvents]);

    for (const state of sortedStates) {
      const row = [state];
      for (const event of sortedEvents) {
        const target = this._transitions.get(transitionKey(state, event)) ?? "\u2014";
        row.push(target);
      }
      rows.push(row);
    }

    return rows;
  }
}
