/// Shared import/validation helpers for the definition layer. Internal to
/// the package: the automata call these from their `fromDefinition`
/// factories. Error strings match the reference exactly.
library;

import 'definitions.dart';

/// `definition.states` resolved to runtime sets, per `definitions.rs`.
///
/// Unlike [transducerStateSets], this rejects an initial state missing
/// from the declared states before checking the flag.
({Set<String> states, String initial, Set<String> accepting})
    definitionStateSets(StateMachineDefinition definition) {
  final states = <String>{};
  final accepting = <String>{};
  final flaggedInitials = <String>[];
  for (final state in definition.states) {
    if (state.id.isEmpty) {
      throw const StateMachineDefinitionError(
          'State identifiers must not be empty');
    }
    if (!states.add(state.id)) {
      throw StateMachineDefinitionError("Duplicate state '${state.id}'");
    }
    if (state.initial) flaggedInitials.add(state.id);
    if (state.accepting) accepting.add(state.id);
  }
  final initial = definition.initial;
  if (initial == null) {
    throw const StateMachineDefinitionError(
        'Definition must declare an initial state');
  }
  if (!states.contains(initial)) {
    throw StateMachineDefinitionError(
        "Initial state '$initial' is not in the definition states");
  }
  if (flaggedInitials.length == 1 && flaggedInitials.single == initial) {
    return (states: states, initial: initial, accepting: accepting);
  }
  if (flaggedInitials.isEmpty) {
    throw const StateMachineDefinitionError(
        'Definition must flag exactly one initial state');
  }
  if (flaggedInitials.length == 1) {
    throw StateMachineDefinitionError(
        "Initial state mismatch: root initial '$initial' but state "
        "'${flaggedInitials.single}' is flagged");
  }
  throw StateMachineDefinitionError(
      'Definition must flag exactly one initial state, found '
      '${debugStringList(flaggedInitials)}');
}

/// `definition.states` resolved for transducer import.
///
/// The reference inlines a variant that never checks `initial` membership:
/// a missing initial can only surface as a flag mismatch. Preserved here.
({Set<String> states, String initial, Set<String> finalStates})
    transducerStateSets(StateMachineDefinition definition) {
  final states = <String>{};
  final finalStates = <String>{};
  final flaggedInitials = <String>[];
  for (final state in definition.states) {
    if (state.id.isEmpty) {
      throw const StateMachineDefinitionError(
          'State identifiers must not be empty');
    }
    if (!states.add(state.id)) {
      throw StateMachineDefinitionError("Duplicate state '${state.id}'");
    }
    if (state.initial) flaggedInitials.add(state.id);
    if (state.finalState || state.accepting) finalStates.add(state.id);
  }
  final initial = definition.initial;
  if (initial == null) {
    throw const StateMachineDefinitionError(
        'Definition must declare an initial state');
  }
  if (flaggedInitials.length == 1 && flaggedInitials.single == initial) {
    return (states: states, initial: initial, finalStates: finalStates);
  }
  if (flaggedInitials.isEmpty) {
    throw const StateMachineDefinitionError(
        'Definition must flag exactly one initial state');
  }
  if (flaggedInitials.length == 1) {
    throw StateMachineDefinitionError(
        "Initial state mismatch: root initial '$initial' but state "
        "'${flaggedInitials.single}' is flagged");
  }
  throw StateMachineDefinitionError(
      'Definition must flag exactly one initial state, found '
      '${debugStringList(flaggedInitials)}');
}

/// Non-empty, duplicate-free entries as a set.
Set<String> uniqueStringSet(String field, List<String> values) {
  final set = <String>{};
  for (final value in values) {
    if (value.isEmpty) {
      throw StateMachineDefinitionError('$field entries must not be empty');
    }
    if (!set.add(value)) {
      throw StateMachineDefinitionError("Duplicate $field entry '$value'");
    }
  }
  return set;
}

/// Reject PDA stack effects on a non-PDA transition.
void rejectStackEffects(String kind, TransitionDefinition transition) {
  if (transition.stackPop != null || transition.stackPush.isNotEmpty) {
    throw StateMachineDefinitionError(
        "$kind transition from '${transition.from}' must not contain "
        'stack effects');
  }
}

/// Check a transition's endpoints against the declared states.
void ensureTransitionStates(
    Set<String> states, TransitionDefinition transition) {
  if (!states.contains(transition.from)) {
    throw StateMachineDefinitionError(
        "Transition source '${transition.from}' is not in the definition "
        'states');
  }
  for (final target in transition.to) {
    if (!states.contains(target)) {
      throw StateMachineDefinitionError(
          "Transition target '$target' is not in the definition states");
    }
  }
}

/// The single target of a DFA/PDA/transducer transition.
String singleTarget(String kind, TransitionDefinition transition) {
  if (transition.to.length == 1) return transition.to.single;
  throw StateMachineDefinitionError(
      "$kind transition from '${transition.from}' on "
      "'${eventLabel(transition)}' must have exactly one target");
}

/// Check an event against the alphabet.
void ensureKnownEvent(Set<String> alphabet, String event) {
  if (!alphabet.contains(event)) {
    throw StateMachineDefinitionError(
        "Transition event '$event' is not in the alphabet "
        '${debugStringList(sortedStrings(alphabet))}');
  }
}

/// Check a stack symbol against the stack alphabet.
void ensureKnownStackSymbol(
    String field, Set<String> stackAlphabet, String symbol) {
  if (!stackAlphabet.contains(symbol)) {
    throw StateMachineDefinitionError(
        "$field symbol '$symbol' is not in the stack alphabet "
        '${debugStringList(sortedStrings(stackAlphabet))}');
  }
}

/// `'epsilon'` for null events, else the event itself.
String eventLabel(TransitionDefinition transition) =>
    transition.on ?? 'epsilon';

/// Scalar-value string order, matching Rust's bytewise `str::cmp`
/// (UTF-8 preserves scalar order; Dart's UTF-16 `compareTo` differs on
/// astral characters).
int compareStrings(String a, String b) {
  final ai = a.runes.iterator;
  final bi = b.runes.iterator;
  while (true) {
    final an = ai.moveNext();
    final bn = bi.moveNext();
    if (!an || !bn) {
      if (an == bn) return 0;
      return an ? 1 : -1;
    }
    if (ai.current != bi.current) return ai.current.compareTo(bi.current);
  }
}

/// Sorted copy of a string set, in scalar order.
List<String> sortedStrings(Set<String> values) {
  final sorted = values.toList()..sort(compareStrings);
  return sorted;
}

/// Rust `{:?}` rendering of a string list: `["a", "b"]`.
String debugStringList(List<String> values) {
  final out = StringBuffer('[');
  for (var i = 0; i < values.length; i++) {
    if (i > 0) out.write(', ');
    out.write(debugEscape(values[i]));
  }
  out.write(']');
  return out.toString();
}
