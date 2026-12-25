/**
 * Non-deterministic Finite Automaton (NFA) with epsilon transitions.
 *
 * === What is an NFA? ===
 *
 * An NFA relaxes the deterministic constraint of a DFA in two ways:
 *
 * 1. **Multiple transitions:** A single (state, input) pair can lead to
 *    multiple target states. The machine explores all possibilities
 *    simultaneously — like spawning parallel universes.
 *
 * 2. **Epsilon transitions:** The machine can jump to another state
 *    without consuming any input. These are "free" moves.
 *
 * === The "parallel universes" model ===
 *
 * Think of an NFA as a machine that clones itself at every non-deterministic
 * choice point. All clones run in parallel:
 *
 *     - A clone that reaches a dead end (no transition) simply vanishes.
 *     - A clone that reaches an accepting state means the whole NFA accepts.
 *     - If ALL clones die without reaching an accepting state, the NFA rejects.
 *
 * The NFA accepts if there EXISTS at least one path through the machine
 * that ends in an accepting state.
 *
 * === Why NFAs matter ===
 *
 * NFAs are much easier to construct for certain problems. For example, "does
 * this string contain the substring 'abc'?" is trivial as an NFA (just guess
 * where 'abc' starts) but requires careful tracking as a DFA.
 *
 * Every NFA can be converted to an equivalent DFA via subset construction.
 * This is how regex engines work: regex -> NFA (easy) -> DFA (mechanical) ->
 * efficient execution (O(1) per character).
 *
 * === Formal definition ===
 *
 *     NFA = (Q, Sigma, delta, q0, F)
 *
 *     Q  = finite set of states
 *     Sigma = finite alphabet (input symbols)
 *     delta = transition function: Q x (Sigma | {epsilon}) -> P(Q)
 *          maps (state, input_or_epsilon) to a SET of states
 *     q0 = initial state
 *     F  = accepting states
 *
 * @module nfa
 */

import { LabeledDirectedGraph } from "@coding-adventures/directed-graph";
import { DFA } from "./dfa.js";
import { SmError, StateMachineError } from "./errors.js";
import { compareUtf8, MAX_NAME_BYTES, NameBudget, utf8Length } from "./names.js";
import { dotQuote, Rendering, startNodeId } from "./render.js";
import { SealedSet } from "./sealed-set.js";
import { splitTransitionKey, transitionKey } from "./types.js";

// === Epsilon Sentinel ===
//
// We use the empty string "" as the epsilon symbol. This works because
// no real input alphabet should contain the empty string — input symbols
// are always at least one character long.

/**
 * Sentinel value for epsilon transitions (transitions that consume no input).
 *
 * Used as the event in transition keys to represent "free" moves that
 * don't consume any input character.
 */
export const EPSILON = "";

/**
 * The most states subset construction may build (`max_states` in the Warrant
 * contract). Without a ceiling an NFA of n states can ask for 2^n.
 */
export const MAX_DFA_STATES = 4096;

/**
 * The most NFA rules subset construction may examine (`max_work`): the cost of
 * a conversion can be large even when the number of states is not.
 */
export const MAX_CONVERSION_WORK = 16_777_216;

/**
 * Budgets for {@link NFA.toDfa}. Each may be lowered, never raised: a value
 * above its ceiling, below 1 or not a whole number is INVALID_LIMIT.
 */
export interface ToDfaOptions {
  /** Defaults to {@link MAX_DFA_STATES}. */
  readonly maxStates?: number;
  /** Defaults to {@link MAX_CONVERSION_WORK}. */
  readonly maxWork?: number;
}

/** A caller's budget, or the ceiling; anything outside 1..ceiling is refused. */
function budget(value: number | undefined, ceiling: number): number {
  if (value === undefined) {
    return ceiling;
  }
  if (!Number.isInteger(value) || value < 1 || value > ceiling) {
    throw new StateMachineError(
      SmError.INVALID_LIMIT,
      `A limit must be a whole number from 1 to ${ceiling}`,
      value,
    );
  }
  return value;
}

/**
 * Non-deterministic Finite Automaton with epsilon transitions.
 *
 * An NFA can be in multiple states simultaneously. Processing an input
 * event means: for each current state, find all transitions on that
 * event, take the union of target states, then compute the epsilon
 * closure of the result.
 *
 * The NFA accepts an input sequence if, after processing all inputs,
 * ANY of the current states is an accepting state.
 *
 * @example
 * ```typescript
 * // NFA that accepts strings containing "ab"
 * const nfa = new NFA(
 *   new Set(["q0", "q1", "q2"]),
 *   new Set(["a", "b"]),
 *   new Map([
 *     ["q0\0a", new Set(["q0", "q1"])],  // non-deterministic!
 *     ["q0\0b", new Set(["q0"])],
 *     ["q1\0b", new Set(["q2"])],
 *     ["q2\0a", new Set(["q2"])],
 *     ["q2\0b", new Set(["q2"])],
 *   ]),
 *   "q0",
 *   new Set(["q2"]),
 * );
 * nfa.accepts(["a", "b"]); // true
 * nfa.accepts(["b", "a"]); // false
 * ```
 */
export class NFA {
  private readonly _states: ReadonlySet<string>;
  private readonly _alphabet: ReadonlySet<string>;
  private readonly _transitions: Map<string, ReadonlySet<string>>;
  private readonly _initial: string;
  private readonly _accepting: ReadonlySet<string>;

  // The same rules, without the epsilon ones, by state and then by symbol, so
  // that subset construction only ever looks at rules that exist.
  private readonly _symbolRules: Map<string, Map<string, ReadonlySet<string>>>;

  // --- Internal graph representation ---
  //
  // We maintain a LabeledDirectedGraph alongside the _transitions Map.
  // The Map is kept for O(1) lookups in process(), epsilonClosure(),
  // accepts(), and toDfa() — the performance-critical paths.
  // The graph captures the structure of the NFA for introspection and
  // future algorithmic queries.
  //
  // Epsilon transitions use the EPSILON constant ("") as the edge label,
  // preserving the distinction between input-consuming and free transitions.
  private readonly _graph: LabeledDirectedGraph;

  /** The NFA starts in the epsilon closure of the initial state. */
  private _current: ReadonlySet<string>;
  /** The read-only copy of _current; forgotten whenever _current changes. */
  private _currentView?: SealedSet;

  /**
   * Create a new NFA.
   *
   * @param states - The finite set of states. Must be non-empty.
   * @param alphabet - The finite set of input symbols. Must not contain
   *   the empty string (reserved for epsilon).
   * @param transitions - Map from encoded (state, event_or_epsilon) keys
   *   to a set of target states. Use EPSILON ("") for epsilon transitions.
   *   Keys are created with {@link transitionKey}.
   * @param initial - The starting state. Must be in `states`.
   * @param accepting - The set of accepting/final states.
   *
   * @throws Error if any validation check fails.
   */
  constructor(
    states: Set<string>,
    alphabet: Set<string>,
    transitions: Map<string, Set<string>>,
    initial: string,
    accepting: Set<string>,
  ) {
    if (states.size === 0) {
      throw new StateMachineError(
        SmError.EMPTY_STATE_SET,
        "States set must be non-empty",
      );
    }
    const names = new NameBudget();
    names.declareAll("State", states);
    if (alphabet.has(EPSILON)) {
      throw new StateMachineError(
        SmError.INVALID_NAME,
        "Alphabet must not contain the empty string (reserved for epsilon)",
      );
    }
    names.declareAll("Alphabet symbol", alphabet);
    if (!states.has(initial)) {
      throw new StateMachineError(
        SmError.UNKNOWN_STATE,
        "Initial state is not in the states set",
        initial,
      );
    }
    names.count(initial);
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

    // Validate transitions
    for (const [key, targets] of transitions) {
      const [source, event] = splitTransitionKey(key);

      if (!states.has(source)) {
        throw new StateMachineError(
          SmError.UNKNOWN_STATE,
          "Transition source is not in the states set",
          source,
        );
      }
      if (event !== EPSILON && !alphabet.has(event)) {
        throw new StateMachineError(
          SmError.UNKNOWN_SYMBOL,
          "Transition event is not in the alphabet and is not epsilon",
          event,
        );
      }
      for (const t of targets) {
        if (!states.has(t)) {
          throw new StateMachineError(
            SmError.UNKNOWN_STATE,
            "Transition target is not in the states set",
            t,
          );
        }
        // One rule per (source, event, target); epsilon has no name.
        names.count(source);
        names.count(event);
        names.count(t);
      }
    }

    this._states = new Set(states);
    this._alphabet = new Set(alphabet);
    this._transitions = new Map(
      [...transitions.entries()].map(([k, v]) => [k, new Set(v)] as const),
    );
    this._initial = initial;
    this._accepting = new Set(accepting);

    this._symbolRules = new Map();
    for (const [key, targets] of this._transitions) {
      const [source, event] = splitTransitionKey(key);
      if (event === EPSILON) {
        continue;
      }
      let rules = this._symbolRules.get(source);
      if (rules === undefined) {
        rules = new Map();
        this._symbolRules.set(source, rules);
      }
      rules.set(event, targets);
    }

    // --- Build internal graph representation ---
    //
    // Each state becomes a node. Each transition (source, event) -> targets
    // becomes labeled edges from source to each target with the event as label.
    // Epsilon transitions use the EPSILON constant ("") as the label.
    this._graph = new LabeledDirectedGraph();
    for (const state of states) {
      this._graph.addNode(state);
    }
    for (const [key, targets] of transitions) {
      const [source, event] = splitTransitionKey(key);
      const label = event !== EPSILON ? event : EPSILON;
      for (const target of targets) {
        this._graph.addEdge(source, target, label);
      }
    }

    // The NFA starts in the epsilon closure of the initial state
    this._current = this.epsilonClosure(new Set([initial]));
  }

  // Read-only copies handed out by the getters, made on first use.
  private _statesView?: SealedSet;
  private _alphabetView?: SealedSet;
  private _acceptingView?: SealedSet;

  // === Properties ===

  /** The finite set of states. */
  get states(): ReadonlySet<string> {
    return (this._statesView ??= new SealedSet(this._states));
  }

  /** The finite set of input symbols. */
  get alphabet(): ReadonlySet<string> {
    return (this._alphabetView ??= new SealedSet(this._alphabet));
  }

  /** The initial state. */
  get initial(): string {
    return this._initial;
  }

  /** The set of accepting/final states. */
  get accepting(): ReadonlySet<string> {
    return (this._acceptingView ??= new SealedSet(this._accepting));
  }

  /** The set of states the NFA is currently in (read-only). */
  get currentStates(): ReadonlySet<string> {
    return (this._currentView ??= new SealedSet(this._current));
  }

  // === Epsilon Closure ===

  /**
   * Compute the epsilon closure of a set of states.
   *
   * Starting from the given states, follow ALL epsilon transitions
   * recursively. Return the full set of states reachable via zero or
   * more epsilon transitions.
   *
   * This is the key operation that makes NFAs work: before and after
   * processing each input, we expand to include all states reachable
   * via "free" epsilon moves.
   *
   * The algorithm is a simple BFS over epsilon edges:
   *
   *     1. Start with the input set
   *     2. For each state, find epsilon transitions
   *     3. Add all targets to the set
   *     4. Repeat until no new states are found
   *
   * @param states - The starting set of states.
   * @returns A Set of all states reachable via epsilon transitions
   *   from any state in the input set.
   *
   * @example
   * ```typescript
   * // Given: q0 --epsilon--> q1 --epsilon--> q2
   * nfa.epsilonClosure(new Set(["q0"])); // Set(["q0", "q1", "q2"])
   * ```
   */
  epsilonClosure(states: ReadonlySet<string>): Set<string> {
    return this.closure(states, () => {});
  }

  /** {@link epsilonClosure}, telling `spend` how many rules it looks at. */
  private closure(
    states: ReadonlySet<string>,
    spend: (rules: number) => void,
  ): Set<string> {
    const closure = new Set(states);
    const worklist = [...states];

    while (worklist.length > 0) {
      const state = worklist.pop()!;
      // Find epsilon transitions from this state
      const targets =
        this._transitions.get(transitionKey(state, EPSILON)) ??
        new Set<string>();
      spend(targets.size);
      for (const target of targets) {
        if (!closure.has(target)) {
          closure.add(target);
          worklist.push(target);
        }
      }
    }

    return closure;
  }

  // === Processing ===

  /**
   * Process one input event and return the new set of states.
   *
   * For each current state, find all transitions on this event.
   * Take the union of all target states, then compute the epsilon
   * closure of the result.
   *
   * @param event - An input symbol from the alphabet.
   * @returns The new set of current states after processing.
   * @throws Error if the event is not in the alphabet.
   */
  process(event: string): ReadonlySet<string> {
    if (!this._alphabet.has(event)) {
      throw new StateMachineError(
        SmError.UNKNOWN_SYMBOL,
        "Event is not in the alphabet",
        event,
      );
    }

    // Collect all target states from all current states
    const nextStates = new Set<string>();
    for (const state of this._current) {
      const targets =
        this._transitions.get(transitionKey(state, event)) ??
        new Set<string>();
      for (const t of targets) {
        nextStates.add(t);
      }
    }

    // Expand via epsilon closure
    this._current = this.epsilonClosure(nextStates);
    this._currentView = undefined;
    return this.currentStates;
  }

  /**
   * Process a sequence of inputs and return the trace.
   *
   * Each entry in the trace is: [states_before, event, states_after].
   *
   * @param events - A list of input symbols.
   * @returns A list of [before_states, event, after_states] tuples.
   */
  processSequence(
    events: string[],
  ): Array<[ReadonlySet<string>, string, ReadonlySet<string>]> {
    const trace: Array<[ReadonlySet<string>, string, ReadonlySet<string>]> = [];
    for (const event of events) {
      const before = this.currentStates;
      this.process(event);
      trace.push([before, event, this.currentStates]);
    }
    return trace;
  }

  /**
   * Check if the NFA accepts the input sequence.
   *
   * The NFA accepts if, after processing all inputs, ANY of the
   * current states is an accepting state.
   *
   * Does NOT modify the NFA's current state — runs on a copy.
   *
   * @param events - A list of input symbols.
   * @returns True if the NFA accepts, false otherwise.
   */
  accepts(events: string[]): boolean {
    // Simulate without modifying this NFA's state
    let current = this.epsilonClosure(new Set([this._initial]));

    for (const event of events) {
      if (!this._alphabet.has(event)) {
        throw new StateMachineError(
          SmError.UNKNOWN_SYMBOL,
          "Event is not in the alphabet",
          event,
        );
      }
      const nextStates = new Set<string>();
      for (const state of current) {
        const targets =
          this._transitions.get(transitionKey(state, event)) ??
          new Set<string>();
        for (const t of targets) {
          nextStates.add(t);
        }
      }
      current = this.epsilonClosure(nextStates);

      // If no states are active, the NFA is dead — reject early
      if (current.size === 0) {
        return false;
      }
    }

    for (const s of current) {
      if (this._accepting.has(s)) {
        return true;
      }
    }
    return false;
  }

  /**
   * Reset to the initial state (with epsilon closure).
   */
  reset(): void {
    this._current = this.epsilonClosure(new Set([this._initial]));
    this._currentView = undefined;
  }

  // === Conversion to DFA ===

  /**
   * Convert this NFA to an equivalent DFA using subset construction.
   *
   * === The Subset Construction Algorithm ===
   *
   * The key insight: if an NFA can be in states {q0, q1, q3}
   * simultaneously, we create a single DFA state representing that
   * entire set. The DFA's states are sets of NFA states.
   *
   * Algorithm:
   *     1. Start with d0 = epsilon-closure({q0})
   *     2. For each DFA state D and each input symbol a:
   *         - For each NFA state q in D, find delta(q, a)
   *         - Take the union of all targets
   *         - Compute epsilon-closure of the union
   *         - That is the new DFA state D'
   *     3. Repeat until no new DFA states are discovered
   *     4. A DFA state is accepting if it contains ANY NFA accepting state
   *
   * DFA state names are generated from sorted NFA state names:
   *     Set(["q0", "q1"]) -> "{q0,q1}"
   *
   * === It has to be bounded ===
   *
   * An NFA with n states can need 2^n DFA states. "The k-th symbol from the
   * end is an a" takes k + 1 NFA states and 2^k DFA states, so 18 states ask
   * for 131,072. The conversion therefore stops with an error at
   * MAX_DFA_STATES states, or after examining MAX_CONVERSION_WORK rules, and
   * the result's names obey the same size limits as any definition. Each
   * budget is checked before the thing it pays for is stored.
   *
   * @param options - Lower budgets, if wanted.
   * @returns A DFA that recognizes exactly the same language as this NFA.
   * @throws StateMachineError STATE_LIMIT_EXCEEDED, WORK_LIMIT_EXCEEDED,
   *   NAME_LIMIT_EXCEEDED, DEFINITION_LIMIT_EXCEEDED or INVALID_LIMIT.
   */
  toDfa(options: ToDfaOptions = {}): DFA {
    const maxStates = budget(options.maxStates, MAX_DFA_STATES);
    const maxWork = budget(options.maxWork, MAX_CONVERSION_WORK);
    let work = 0;
    const spend = (rules: number): void => {
      work += rules;
      if (work > maxWork) {
        throw new StateMachineError(
          SmError.WORK_LIMIT_EXCEEDED,
          "Subset construction would examine too many rules",
        );
      }
    };
    // The sizes of the DFA's names, counted as the DFA constructor will.
    const names = new NameBudget();
    for (const event of this._alphabet) {
      names.count(event);
    }

    // Track DFA states and transitions as we discover them
    const dfaStates = new Set<string>();
    const dfaTransitions = new Map<string, string>();
    const dfaAccepting = new Set<string>();
    const worklist: Array<[string, ReadonlySet<string>]> = [];

    // Record a set of NFA states as a DFA state, if it is a new one.
    const discover = (name: string, members: ReadonlySet<string>): void => {
      if (dfaStates.has(name)) {
        return;
      }
      if (dfaStates.size === maxStates) {
        throw new StateMachineError(
          SmError.STATE_LIMIT_EXCEEDED,
          `Subset construction needs more than ${maxStates} states`,
        );
      }
      names.count(name);
      dfaStates.add(name);
      worklist.push([name, members]);
      for (const s of members) {
        if (this._accepting.has(s)) {
          names.count(name);
          dfaAccepting.add(name);
          break;
        }
      }
    };

    // Step 1: initial DFA state = epsilon-closure of NFA initial state
    const startClosure = this.closure(new Set([this._initial]), spend);
    const dfaStart = stateSetName(startClosure);
    names.count(dfaStart);
    discover(dfaStart, startClosure);

    // Step 2-3: search over DFA states
    while (worklist.length > 0) {
      const [currentName, currentNfaStates] = worklist.pop()!;

      // Gather, for each symbol, the targets of the current states' rules
      const moves = new Map<string, Set<string>>();
      for (const nfaState of currentNfaStates) {
        for (const [event, targets] of this._symbolRules.get(nfaState) ?? []) {
          spend(targets.size);
          let next = moves.get(event);
          if (next === undefined) {
            next = new Set();
            moves.set(event, next);
          }
          for (const t of targets) {
            next.add(t);
          }
        }
      }

      // A symbol with no target gets no transition (the DFA is incomplete)
      for (const event of [...moves.keys()].sort(compareUtf8)) {
        const targets = moves.get(event)!;
        if (targets.size === 0) {
          continue;
        }
        // Epsilon closure of the result
        const nextClosure = this.closure(targets, spend);
        const nextName = stateSetName(nextClosure);
        discover(nextName, nextClosure);

        // Record this DFA transition
        names.count(currentName);
        names.count(event);
        names.count(nextName);
        dfaTransitions.set(transitionKey(currentName, event), nextName);
      }
    }

    return new DFA(
      dfaStates,
      new Set(this._alphabet),
      dfaTransitions,
      dfaStart,
      dfaAccepting,
    );
  }

  // === Visualization ===

  /**
   * Return a Graphviz DOT representation of this NFA.
   *
   * Epsilon transitions are labeled "epsilon". Non-deterministic transitions
   * (multiple targets) produce multiple edges from the same source.
   *
   * @returns A string in DOT format.
   */
  toDot(): string {
    const lines = new Rendering();
    lines.push("digraph NFA {");
    lines.push("    rankdir=LR;");
    lines.push("");

    // Start arrow
    const start = startNodeId(this._states);
    lines.push(`    ${start} [shape=point, width=0.2];`);
    lines.push(`    ${start} -> ${dotQuote(this._initial)};`);
    lines.push("");

    // State shapes
    for (const state of [...this._states].sort(compareUtf8)) {
      const shape = this._accepting.has(state) ? "doublecircle" : "circle";
      lines.push(`    ${dotQuote(state)} [shape=${shape}];`);
    }
    lines.push("");

    // Transitions — group by (source, target) to combine labels
    const edgeLabels = new Map<string, string[]>();
    const sortedEntries = [...this._transitions.entries()].sort(
      ([a], [b]) => compareUtf8(a, b),
    );

    for (const [key, targets] of sortedEntries) {
      const [source, event] = splitTransitionKey(key);
      const label = event === EPSILON ? "\u03B5" : event;
      for (const target of [...targets].sort(compareUtf8)) {
        const edgeKey = `${source}\0${target}`;
        if (!edgeLabels.has(edgeKey)) {
          edgeLabels.set(edgeKey, []);
        }
        edgeLabels.get(edgeKey)!.push(label);
      }
    }

    const sortedEdges = [...edgeLabels.entries()].sort(
      ([a], [b]) => compareUtf8(a, b),
    );
    for (const [edgeKey, labels] of sortedEdges) {
      const sep = edgeKey.indexOf("\0");
      const source = edgeKey.substring(0, sep);
      const target = edgeKey.substring(sep + 1);
      const label = labels.join(", ");
      lines.push(
        `    ${dotQuote(source)} -> ${dotQuote(target)} [label=${dotQuote(label)}];`,
      );
    }

    lines.push("}");
    return lines.toString();
  }
}

/**
 * Convert a Set of state names to a DFA state name.
 *
 * The name is deterministic: state names sorted by their UTF-8 bytes, joined
 * with commas and wrapped in braces.
 *
 * It must also be *injective* -- two different sets must never get the same
 * name, or subset construction and minimisation would silently fuse two states
 * and change the language. Joining alone is not enough:
 *
 *     {"a,b"}     -> "{a,b}"
 *     {"a", "b"}  -> "{a,b}"      (collision!)
 *
 * So the four characters that give the name its structure -- backslash,
 * comma, "{" and "}" -- are written with a backslash in front when they occur
 * inside a member:
 *
 *     {"a,b"}     -> "{a\\,b}"
 *     {"a", "b"}  -> "{a,b}"
 *
 * Names without those characters come out exactly as before. A name that does
 * use them (say, the states of an already converted DFA being merged again) is
 * escaped once more. The one pair that still prints alike is {} and {""},
 * both "{}"; neither conversion ever makes a state out of the empty set.
 *
 * @param states - The set of NFA states
 * @returns A canonical name like "{q0,q1,q2}"
 *
 * @example
 * ```typescript
 * stateSetName(new Set(["q0", "q2", "q1"])); // "{q0,q1,q2}"
 * ```
 */
export function stateSetName(states: ReadonlySet<string>): string {
  // The name must fit MAX_NAME_BYTES. It is at least "{" + commas + "}", so a
  // huge set is refused before any work is done on it.
  const tooLong = (): never => {
    throw new StateMachineError(
      SmError.NAME_LIMIT_EXCEEDED,
      `A state set name must not exceed ${MAX_NAME_BYTES} bytes`,
    );
  };
  if (states.size > MAX_NAME_BYTES) {
    tooLong();
  }
  let bytes = 2 + Math.max(0, states.size - 1);
  const members: string[] = [];
  for (const member of [...states].sort(compareUtf8)) {
    const escaped = member.replace(/[\\,{}]/g, "\\$&");
    bytes += utf8Length(escaped);
    if (bytes > MAX_NAME_BYTES) {
      tooLong();
    }
    members.push(escaped);
  }
  return "{" + members.join(",") + "}";
}
