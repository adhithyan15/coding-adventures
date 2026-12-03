/// Effectful state machines for tokenizer-style runtimes: an ordered,
/// deterministic state machine whose transitions emit portable effects.
library;

import 'definition_codec.dart';
import 'definitions.dart';

/// Serialized transition event used for "match any non-EOF input".
const String anyInput = r'$any';

/// Serialized transition event used for the end-of-input sentinel.
const String endInput = r'$end';

/// Input presented to an [EffectfulStateMachine] for one step.
sealed class EffectfulInput {
  const EffectfulInput();

  /// Create an ordinary input event.
  const factory EffectfulInput.event(String value) = EffectfulEvent;

  /// Create the end-of-input sentinel.
  const factory EffectfulInput.end() = EffectfulEnd;
}

/// A real input event or character class.
final class EffectfulEvent extends EffectfulInput {
  const EffectfulEvent(this.value);

  /// The event.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is EffectfulEvent && other.value == value;

  @override
  int get hashCode => Object.hash('event', value);

  @override
  String toString() => "EffectfulEvent('$value')";
}

/// End-of-input sentinel. Not a byte, not part of the machine alphabet.
final class EffectfulEnd extends EffectfulInput {
  const EffectfulEnd();

  @override
  bool operator ==(Object other) => other is EffectfulEnd;

  @override
  int get hashCode => 'end'.hashCode;

  @override
  String toString() => 'EffectfulEnd()';
}

/// How an effectful transition matches the current input.
sealed class EffectfulMatcher {
  const EffectfulMatcher();

  /// Match one declared input event.
  const factory EffectfulMatcher.event(String event) = EffectfulEventMatcher;

  /// Match any one-code-point event contained in this set.
  const factory EffectfulMatcher.oneOf(String values) = EffectfulOneOfMatcher;

  /// Match any one-code-point event in the inclusive scalar range.
  const factory EffectfulMatcher.range({required int start, required int end}) =
      EffectfulRangeMatcher;

  /// Match any non-EOF input event.
  const factory EffectfulMatcher.any() = EffectfulAnyMatcher;

  /// Match the end-of-input sentinel.
  const factory EffectfulMatcher.end() = EffectfulEndMatcher;

  /// The stable definition-layer event identifier for this matcher.
  String asDefinitionEvent() => switch (this) {
        EffectfulEventMatcher(event: final e) => e,
        EffectfulOneOfMatcher() || EffectfulRangeMatcher() => anyInput,
        EffectfulAnyMatcher() => anyInput,
        EffectfulEndMatcher() => endInput,
      };

  bool _matches(EffectfulInput input) {
    final self = this;
    if (self is EffectfulEventMatcher && input is EffectfulEvent) {
      return self.event == input.value;
    }
    if (self is EffectfulOneOfMatcher && input is EffectfulEvent) {
      final ch = _singleScalar(input.value);
      return ch != null && _valuesContains(self.values, ch);
    }
    if (self is EffectfulRangeMatcher && input is EffectfulEvent) {
      final ch = _singleScalar(input.value);
      return ch != null && self.start <= ch && ch <= self.end;
    }
    if (self is EffectfulAnyMatcher && input is EffectfulEvent) return true;
    if (self is EffectfulEndMatcher && input is EffectfulEnd) return true;
    return false;
  }
}

/// Match one declared input event.
final class EffectfulEventMatcher extends EffectfulMatcher {
  const EffectfulEventMatcher(this.event);

  /// The event to match.
  final String event;

  @override
  bool operator ==(Object other) =>
      other is EffectfulEventMatcher && other.event == event;

  @override
  int get hashCode => Object.hash('event', event);
}

/// Match any one-code-point event contained in this set.
final class EffectfulOneOfMatcher extends EffectfulMatcher {
  const EffectfulOneOfMatcher(this.values);

  /// The set to match one code point from.
  final String values;

  @override
  bool operator ==(Object other) =>
      other is EffectfulOneOfMatcher && other.values == values;

  @override
  int get hashCode => Object.hash('oneOf', values);
}

/// Match any one-code-point event in the inclusive scalar range.
final class EffectfulRangeMatcher extends EffectfulMatcher {
  const EffectfulRangeMatcher({required this.start, required this.end});

  /// Inclusive range start, as a scalar value.
  final int start;

  /// Inclusive range end, as a scalar value.
  final int end;

  @override
  bool operator ==(Object other) =>
      other is EffectfulRangeMatcher &&
      other.start == start &&
      other.end == end;

  @override
  int get hashCode => Object.hash('range', start, end);
}

/// Match any non-EOF input event.
final class EffectfulAnyMatcher extends EffectfulMatcher {
  const EffectfulAnyMatcher();

  @override
  bool operator ==(Object other) => other is EffectfulAnyMatcher;

  @override
  int get hashCode => 'any'.hashCode;
}

/// Match the end-of-input sentinel.
final class EffectfulEndMatcher extends EffectfulMatcher {
  const EffectfulEndMatcher();

  @override
  bool operator ==(Object other) => other is EffectfulEndMatcher;

  @override
  int get hashCode => 'end-matcher'.hashCode;
}

/// The single scalar value of [s], or null unless [s] holds exactly one.
int? _singleScalar(String s) {
  final it = s.runes.iterator;
  if (!it.moveNext()) return null;
  final first = it.current;
  if (it.moveNext()) return null;
  return first;
}

/// Whether scalar [ch] occurs in [values].
bool _valuesContains(String values, int ch) {
  return values.contains(String.fromCharCode(ch));
}

/// One ordered transition in an effectful machine.
class EffectfulTransition {
  const EffectfulTransition({
    required this.source,
    required this.matcher,
    required this.target,
    this.effects = const [],
    this.consume = true,
  });

  /// Source state.
  final String source;

  /// Input matcher.
  final EffectfulMatcher matcher;

  /// Target state.
  final String target;

  /// Portable effect/action names emitted by this transition.
  final List<String> effects;

  /// Whether the caller should advance the input cursor.
  final bool consume;

  /// Attach portable effect/action names to this transition.
  EffectfulTransition withEffects(List<String> effects) {
    return EffectfulTransition(
      source: source,
      matcher: matcher,
      target: target,
      effects: List<String>.of(effects),
      consume: consume,
    );
  }

  /// Set whether this transition consumes input.
  EffectfulTransition consuming(bool consume) {
    return EffectfulTransition(
      source: source,
      matcher: matcher,
      target: target,
      effects: effects,
      consume: consume,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is EffectfulTransition &&
        other.source == source &&
        other.matcher == matcher &&
        other.target == target &&
        _listEquals(other.effects, effects) &&
        other.consume == consume;
  }

  @override
  int get hashCode => Object.hash(
        source,
        matcher,
        target,
        Object.hashAll(effects),
        consume,
      );

  @override
  String toString() =>
      'EffectfulTransition($source -> $target, consume: $consume)';
}

/// Trace record returned for each effectful transition.
class EffectfulStep {
  const EffectfulStep({
    required this.from,
    required this.input,
    required this.to,
    required this.effects,
    required this.consume,
  });

  /// State before the transition.
  final String from;

  /// Input seen by the transition. `null` means EOF.
  final String? input;

  /// State after the transition.
  final String to;

  /// Effects emitted by the transition.
  final List<String> effects;

  /// Whether the transition consumed the input.
  final bool consume;

  @override
  bool operator ==(Object other) {
    return other is EffectfulStep &&
        other.from == from &&
        other.input == input &&
        other.to == to &&
        _listEquals(other.effects, effects) &&
        other.consume == consume;
  }

  @override
  int get hashCode => Object.hash(
        from,
        input,
        to,
        Object.hashAll(effects),
        consume,
      );

  @override
  String toString() => 'EffectfulStep($from -> $to, input: $input)';
}

/// Ordered deterministic state machine with transition effects.
class EffectfulStateMachine {
  EffectfulStateMachine(
    Set<String> states,
    Set<String> alphabet,
    List<EffectfulTransition> transitions,
    String initial,
    Set<String> finalStates,
  )   : _states = Set<String>.unmodifiable(states),
        _alphabet = Set<String>.unmodifiable(alphabet),
        _transitions = List<EffectfulTransition>.unmodifiable(transitions),
        _initial = initial,
        _finalStates = Set<String>.unmodifiable(finalStates),
        _current = initial {
    if (states.isEmpty) {
      throw const StateMachineDefinitionError('States set must be non-empty');
    }
    if (!states.contains(initial)) {
      throw StateMachineDefinitionError(
          "Initial state '$initial' is not in the states set");
    }
    for (final state in finalStates) {
      if (!states.contains(state)) {
        throw StateMachineDefinitionError(
            "Final state '$state' is not in the states set");
      }
    }
    for (final transition in transitions) {
      if (!states.contains(transition.source)) {
        throw StateMachineDefinitionError(
            "Transition source '${transition.source}' is not in the states "
            'set');
      }
      if (!states.contains(transition.target)) {
        throw StateMachineDefinitionError(
            "Transition target '${transition.target}' is not in the states "
            'set');
      }
      final matcher = transition.matcher;
      if (matcher is EffectfulEventMatcher &&
          !alphabet.contains(matcher.event)) {
        throw StateMachineDefinitionError(
            "Transition event '${matcher.event}' is not in the alphabet");
      }
      if (matcher is EffectfulEndMatcher && transition.consume) {
        throw StateMachineDefinitionError(
            "EOF transition from '${transition.source}' must not consume "
            'input');
      }
    }
  }

  /// Import a typed transducer definition into an executable machine.
  factory EffectfulStateMachine.fromDefinition(
      StateMachineDefinition definition) {
    if (definition.kind != MachineKind.transducer) {
      throw StateMachineDefinitionError(
          'Definition kind mismatch: expected transducer, found '
          '${definition.kind.asString}');
    }
    final sets = transducerStateSets(definition);
    final alphabet = uniqueStringSet('alphabet', definition.alphabet);
    if (definition.stackAlphabet.isNotEmpty ||
        definition.initialStack != null) {
      throw const StateMachineDefinitionError(
          'Transducer definitions must not declare stack alphabet or '
          'initial stack');
    }
    final transitions = <EffectfulTransition>[];
    for (final transition in definition.transitions) {
      if (transition.to.length != 1) {
        throw StateMachineDefinitionError(
            "Transducer transition from '${transition.from}' must have "
            'exactly one target');
      }
      if (transition.stackPop != null || transition.stackPush.isNotEmpty) {
        throw StateMachineDefinitionError(
            "Transducer transition from '${transition.from}' must not "
            'contain stack effects');
      }
      final matcher = _importMatcher(transition);
      transitions.add(EffectfulTransition(
        source: transition.from,
        matcher: matcher,
        target: transition.to.single,
        effects: List<String>.of(transition.actions),
        consume: transition.consume,
      ));
    }
    return EffectfulStateMachine(
        sets.states, alphabet, transitions, sets.initial, sets.finalStates);
  }

  final Set<String> _states;
  final Set<String> _alphabet;
  final List<EffectfulTransition> _transitions;
  final String _initial;
  final Set<String> _finalStates;
  String _current;
  final List<EffectfulStep> _trace = [];

  /// Export this machine into the shared typed definition model.
  StateMachineDefinition toDefinition(String name) {
    final states = sortedStrings(_states)
        .map((id) => StateDefinition(
              id: id,
              initial: id == _initial,
              finalState: _finalStates.contains(id),
            ))
        .toList();
    final transitions = _transitions.map((transition) {
      return TransitionDefinition(
        from: transition.source,
        on: transition.matcher.asDefinitionEvent(),
        to: [transition.target],
        matcher: _exportMatcher(transition.matcher),
        actions: List<String>.of(transition.effects),
        consume: transition.consume,
      );
    }).toList();
    return StateMachineDefinition(
      name: name,
      kind: MachineKind.transducer,
      initial: _initial,
      alphabet: sortedStrings(_alphabet),
      states: states,
      transitions: transitions,
    );
  }

  /// The finite set of states.
  Set<String> get states => Set<String>.unmodifiable(_states);

  /// The finite set of ordinary input events.
  Set<String> get alphabet => Set<String>.unmodifiable(_alphabet);

  /// Ordered transition table.
  List<EffectfulTransition> get transitions =>
      List<EffectfulTransition>.unmodifiable(_transitions);

  /// The initial state.
  String get initial => _initial;

  /// The current state.
  String get currentState => _current;

  /// Whether the machine declares [state].
  bool hasState(String state) => _states.contains(state);

  /// Force the current state to one of the declared machine states.
  void setCurrentState(String state) {
    if (!_states.contains(state)) {
      throw StateMachineDefinitionError("Unknown state '$state'");
    }
    _current = state;
  }

  /// Whether the current state is final.
  bool isFinal() => _finalStates.contains(_current);

  /// Execution trace.
  List<EffectfulStep> get trace => List<EffectfulStep>.unmodifiable(_trace);

  /// Reset the machine to its initial state and clear its trace.
  void reset() {
    _current = _initial;
    _trace.clear();
  }

  /// Process one input event or EOF sentinel and return the emitted effects.
  EffectfulStep process(EffectfulInput input) {
    if (input is EffectfulEvent &&
        !_alphabet.contains(input.value) &&
        !_currentStateHasBroadTransition()) {
      throw StateMachineDefinitionError(
          "Event '${input.value}' is not in the alphabet");
    }
    EffectfulTransition? found;
    for (final transition in _transitions) {
      if (transition.source == _current && transition.matcher._matches(input)) {
        found = transition;
        break;
      }
    }
    if (found == null) {
      throw StateMachineDefinitionError(
          "No transition from state '$_current' on ${_inputLabel(input)}");
    }
    final step = EffectfulStep(
      from: _current,
      input: input is EffectfulEvent ? input.value : null,
      to: found.target,
      effects: List<String>.of(found.effects),
      consume: found.consume,
    );
    _current = found.target;
    _trace.add(step);
    return step;
  }

  bool _currentStateHasBroadTransition() {
    return _transitions.any((transition) =>
        transition.source == _current &&
        (transition.matcher is EffectfulAnyMatcher ||
            transition.matcher is EffectfulOneOfMatcher ||
            transition.matcher is EffectfulRangeMatcher));
  }
}

/// Import one transition's matcher from definition data.
EffectfulMatcher _importMatcher(TransitionDefinition transition) {
  final matcher = transition.matcher;
  if (matcher != null) {
    return switch (matcher) {
      MatcherLiteral(value: final e) => EffectfulMatcher.event(e),
      MatcherOneOf(values: final v) => EffectfulMatcher.oneOf(v),
      MatcherRange(start: final s, end: final e) => EffectfulMatcher.range(
          start: _singleCharBound('range.start', s),
          end: _singleCharBound('range.end', e)),
      MatcherAnything() => const EffectfulMatcher.any(),
      MatcherEof() => const EffectfulMatcher.end(),
      _ => throw StateMachineDefinitionError(
          'Transducer matcher ${matcher.debugString} is not executable by '
          'EffectfulStateMachine yet'),
    };
  }
  final on = transition.on;
  if (on == anyInput) return const EffectfulMatcher.any();
  if (on == endInput) return const EffectfulMatcher.end();
  if (on != null) return EffectfulMatcher.event(on);
  throw StateMachineDefinitionError(
      "Transducer transition from '${transition.from}' must use `\$end` for "
      'EOF, not null');
}

/// Export one matcher back to definition data.
MatcherDefinition _exportMatcher(EffectfulMatcher matcher) {
  return switch (matcher) {
    EffectfulEventMatcher(event: final e) => MatcherDefinition.literal(e),
    EffectfulOneOfMatcher(values: final v) => MatcherDefinition.oneOf(v),
    EffectfulRangeMatcher(start: final s, end: final e) =>
      MatcherDefinition.range(
          start: String.fromCharCode(s), end: String.fromCharCode(e)),
    EffectfulAnyMatcher() => const MatcherDefinition.anything(),
    EffectfulEndMatcher() => const MatcherDefinition.eof(),
  };
}

/// Exactly one scalar value, or an import error naming [field].
int _singleCharBound(String field, String value) {
  final it = value.runes.iterator;
  if (!it.moveNext()) {
    throw StateMachineDefinitionError(
        '$field must contain exactly one code point');
  }
  final first = it.current;
  if (it.moveNext()) {
    throw StateMachineDefinitionError(
        '$field must contain exactly one code point');
  }
  return first;
}

String _inputLabel(EffectfulInput input) {
  return switch (input) {
    EffectfulEvent(value: final e) => "'$e'",
    EffectfulEnd() => 'EOF',
  };
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
