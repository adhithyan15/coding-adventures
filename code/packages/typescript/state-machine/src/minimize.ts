/**
 * DFA Minimization by partition refinement.
 *
 * === What is DFA minimization? ===
 *
 * Two DFA states are **equivalent** if, for every possible input sequence,
 * they either both lead to acceptance or both lead to rejection. Equivalent
 * states can be merged without changing the language the DFA recognizes.
 *
 * DFA minimization finds and merges all equivalent states, producing the
 * **smallest possible DFA** for a given regular language. This minimal DFA
 * is unique (up to state renaming) — no matter how you construct a DFA for
 * a language, minimization always produces the same result.
 *
 * === Why minimize? ===
 *
 * 1. **Efficiency:** Fewer states = less memory, faster lookup tables.
 * 2. **Canonical form:** Two DFAs recognize the same language if and only if
 *    their minimal forms are identical (after renaming). This gives us a way
 *    to test language equivalence.
 * 3. **Clean up subset construction:** Converting an NFA to a DFA via subset
 *    construction often produces many redundant states. Minimization removes
 *    them.
 *
 * === The algorithm (Moore's partition refinement) ===
 *
 * 1. Start with two groups: accepting states and non-accepting states.
 *    (These are definitely NOT equivalent to each other.)
 *
 * 2. Give each state a "signature": its own group, followed by the group it
 *    reaches on each input symbol.
 *
 * 3. States with different signatures go into different groups. Repeat until
 *    the number of groups stops growing.
 *
 * 4. Each final group becomes one state in the minimized DFA.
 *
 * Each round costs O(states * symbols) and there are at most as many rounds
 * as states, so the whole run is O(states^2 * symbols) in the worst case: a
 * long chain of states, each told apart one round after the next. Hopcroft's
 * algorithm does better, O(symbols * states * log states); it is not what is
 * implemented here.
 *
 * Because of that square there is a work budget: each round costs
 * states * symbols units and is paid for before it runs. A machine that needs
 * more than MAX_WORK units is refused, not ground through.
 *
 * === Missing rules ===
 *
 * A DFA here may be *partial*: some (state, symbol) pairs have no rule, and a
 * word that needs one is rejected. That is exactly what happens in a "trap"
 * state, one from which nothing is ever accepted:
 *
 *     i --a--> x --a--> trap (loops on everything)     x has no rule on b
 *
 * "go to trap" and "no rule" mean the same, so they must not tell two states
 * apart. We therefore complete a partial machine with one private dead state,
 * refine, and then delete the dead state's whole group — the trap states with
 * it. The result is the *trim* minimal DFA.
 *
 * A complete input stays complete: its trap state, if any, is kept.
 *
 * @module minimize
 */

import { DFA, readDfa } from "./dfa.js";
import { SmError, StateMachineError } from "./errors.js";
import {
  checkStateCount,
  checkSymbolCount,
  lowered,
  MAX_STATES,
  MAX_SYMBOLS,
  MAX_WORK,
  workMeter,
} from "./limits.js";
import { compareUtf8, NameBudget } from "./names.js";
import { stateSetName } from "./nfa.js";
import { transitionKey } from "./types.js";

/**
 * Limits for {@link minimize}. Each may be lowered, never raised: a value
 * above its ceiling, below 1 or not a whole number is INVALID_LIMIT.
 */
export interface MinimizeOptions {
  /** Defaults to MAX_STATES. */
  readonly maxStates?: number;
  /** Defaults to MAX_SYMBOLS. */
  readonly maxSymbols?: number;
  /** Defaults to MAX_WORK. */
  readonly maxWork?: number;
}

/**
 * Minimize a DFA.
 *
 * Returns a new DFA with the minimum number of states that recognizes
 * the same language as the input DFA. Unreachable states are removed
 * first, then equivalent states are merged.
 *
 * - A complete input gives the minimal complete DFA.
 * - A partial input (judged on its reachable states) gives the minimal DFA
 *   with no trap state: missing rules stay missing. If the language is empty
 *   there is no smaller machine than one state, so the initial state's group
 *   is kept, looping on every symbol.
 *
 * @param dfa - The DFA to minimize.
 * @param options - Lower limits, if wanted.
 * @returns A new, minimized DFA.
 * @throws Error (NAME_COLLISION) if a merged state would get the name of
 *   another state of the result, which would silently fuse the two.
 * @throws StateMachineError STATE_LIMIT_EXCEEDED, SYMBOL_LIMIT_EXCEEDED,
 *   WORK_LIMIT_EXCEEDED or INVALID_LIMIT.
 *
 * @example
 * ```typescript
 * const small = minimize(big);
 * small.states.size < big.states.size; // true (if there were redundant states)
 * ```
 */
export function minimize(dfa: DFA, options: MinimizeOptions = {}): DFA {
  // Judge the sizes before anything proportional to them is built.
  const machine = readDfa(dfa);
  checkStateCount(machine.stateCount, lowered(options.maxStates, MAX_STATES));
  checkSymbolCount(
    machine.symbolCount,
    lowered(options.maxSymbols, MAX_SYMBOLS),
  );
  const maxWork = lowered(options.maxWork, MAX_WORK);
  const spend = workMeter(maxWork);

  // Step 0: keep only reachable states, and number them.
  const states = [...dfa.reachableStates()].sort(compareUtf8);
  const alphabet = machine.symbols().sort(compareUtf8);
  const numberOf = new Map(states.map((state, i) => [state, i]));

  // Step 1: the transition table. The dead state, if needed, is number
  // states.length. It has no name, so it cannot collide with a real one.
  const dead = states.length;
  let partial = false;
  // One round reads every entry of the table (one row at least, even with no
  // symbols). If the budget cannot pay for one, do not build the table.
  const width = Math.max(1, alphabet.length);
  if (states.length * width > maxWork) {
    spend(states.length * width);
  }
  const next = states.map((state) =>
    alphabet.map((symbol) => {
      const target = machine.target(state, symbol);
      if (target === undefined) {
        partial = true;
        return dead;
      }
      // A rule from a reachable state leads to a reachable state.
      return numberOf.get(target)!;
    }),
  );
  if (partial) {
    next.push(alphabet.map(() => dead));
  }

  // Step 2: initial groups — 1 for accepting, 0 for the rest.
  let group: number[] = next.map((_, i) =>
    i < states.length && machine.isAccepting(states[i]) ? 1 : 0,
  );
  let count = new Set(group).size;

  // Step 3: refine until the number of groups stops growing. A signature
  // starts with the old group, so groups are only ever split.
  for (;;) {
    spend(next.length * width);
    const ids = new Map<string, number>();
    group = next.map((targets, i) => {
      const signature = [group[i], ...targets.map((t) => group[t])].join(" ");
      let id = ids.get(signature);
      if (id === undefined) {
        id = ids.size;
        ids.set(signature, id);
      }
      return id;
    });
    if (ids.size === count) {
      break;
    }
    count = ids.size;
  }

  // Step 4: build the minimized DFA.
  const initial = numberOf.get(dfa.initial)!;
  // The dead state's group is deleted, unless the initial state is in it.
  const dropped =
    partial && group[dead] !== group[initial] ? group[dead] : undefined;

  // The real members of each surviving group, in sorted order.
  const members = new Map<number, number[]>();
  states.forEach((_, i) => {
    if (group[i] === dropped) {
      return;
    }
    const list = members.get(group[i]);
    if (list === undefined) {
      members.set(group[i], [i]);
    } else {
      list.push(i);
    }
  });

  // Single-state groups keep their name. Larger groups get a composite name
  // like "{q1,q2}" (escaped, see stateSetName).
  const nameOf = new Map<number, string>();
  const newStates = new Set<string>();
  for (const [id, list] of members) {
    const name =
      list.length === 1
        ? states[list[0]]
        : stateSetName(new Set(list.map((i) => states[i])));
    // A state that was left alone may already be called "{p,q}". The message
    // is fixed: it does not repeat names taken from the input.
    if (newStates.has(name)) {
      throw new StateMachineError(
        SmError.NAME_COLLISION,
        "NAME_COLLISION: a merged state's name is already another state's name",
        name,
      );
    }
    nameOf.set(id, name);
    newStates.add(name);
  }

  // A merged name is longer than its members, and it is written into every
  // rule that reaches it. Count as we go, so that a result too big to be a
  // definition is refused before it is built.
  const budget = new NameBudget();
  const newTransitions = new Map<string, string>();
  const newAccepting = new Set<string>();
  for (const [id, list] of members) {
    const name = nameOf.get(id)!;
    if (list.some((i) => machine.isAccepting(states[i]))) {
      newAccepting.add(name);
    }
    // All members behave alike, so the first one speaks for the group.
    alphabet.forEach((symbol, s) => {
      const target = group[next[list[0]][s]];
      if (target !== dropped) {
        budget.count(name);
        budget.count(symbol);
        budget.count(nameOf.get(target)!);
        newTransitions.set(transitionKey(name, symbol), nameOf.get(target)!);
      }
    });
  }

  return new DFA(
    newStates,
    new Set(alphabet),
    newTransitions,
    nameOf.get(group[initial])!,
    newAccepting,
  );
}
