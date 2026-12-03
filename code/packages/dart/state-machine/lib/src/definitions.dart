/// Typed state-machine definitions: the neutral layer between the
/// executable automata ([DFA], [NFA], [PushdownAutomaton],
/// [EffectfulStateMachine]) and every file format or code generator that
/// describes them. A [StateMachineDefinition] is just typed data — it does
/// not read or write TOML, JSON, SCXML, or generated source.
library;

/// Machine families supported by the shared definition model.
enum MachineKind {
  /// Deterministic finite automaton.
  dfa,

  /// Nondeterministic finite automaton.
  nfa,

  /// Deterministic pushdown automaton.
  pda,

  /// Collection of named sub-machines with mode switches.
  modal,

  /// Statechart-style event machine.
  statechart,

  /// Effectful state machine that emits outputs.
  transducer;

  /// The stable lowercase identifier for this machine family.
  String get asString => switch (this) {
        MachineKind.dfa => 'dfa',
        MachineKind.nfa => 'nfa',
        MachineKind.pda => 'pda',
        MachineKind.modal => 'modal',
        MachineKind.statechart => 'statechart',
        MachineKind.transducer => 'transducer',
      };
}

/// A failure to import or validate a [StateMachineDefinition].
final class StateMachineDefinitionError implements Exception {
  const StateMachineDefinitionError(this.message);

  /// A human-readable description of what went wrong.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is StateMachineDefinitionError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'StateMachineDefinitionError: $message';
}

/// Named token shape declared by a lexer-profile definition.
class TokenDefinition {
  const TokenDefinition({required this.name, this.fields = const []});

  /// Stable token identifier.
  final String name;

  /// Named fields carried by this token.
  final List<String> fields;

  @override
  bool operator ==(Object other) {
    return other is TokenDefinition &&
        other.name == name &&
        _listEquals(other.fields, fields);
  }

  @override
  int get hashCode => Object.hash(name, Object.hashAll(fields));

  @override
  String toString() => 'TokenDefinition(name: $name, fields: $fields)';
}

/// Typed matcher object used by lexer-profile definitions.
sealed class MatcherDefinition {
  const MatcherDefinition();

  /// Match one literal event or code point.
  const factory MatcherDefinition.literal(String value) = MatcherLiteral;

  /// Match end-of-input.
  const factory MatcherDefinition.eof() = MatcherEof;

  /// Match any non-EOF input.
  const factory MatcherDefinition.anything() = MatcherAnything;

  /// Match one named input class.
  const factory MatcherDefinition.class_(String name) = MatcherClass;

  /// Match any character from a one-of set.
  const factory MatcherDefinition.oneOf(String values) = MatcherOneOf;

  /// Match any character in the inclusive range.
  const factory MatcherDefinition.range(
      {required String start, required String end}) = MatcherRange;

  /// Match any member of the listed named classes.
  const factory MatcherDefinition.anyOfClasses(List<String> classes) =
      MatcherAnyOfClasses;

  /// Match only if the nested matcher succeeds without consuming input.
  const factory MatcherDefinition.lookahead(MatcherDefinition nested) =
      MatcherLookahead;

  /// Rust `{:?}` rendering, used by the unhandled-matcher diagnostic.
  String get debugString => switch (this) {
        MatcherLiteral(value: final v) => 'Literal(${debugEscape(v)})',
        MatcherEof() => 'Eof',
        MatcherAnything() => 'Anything',
        MatcherClass(name: final n) => 'Class(${debugEscape(n)})',
        MatcherOneOf(values: final v) => 'OneOf(${debugEscape(v)})',
        MatcherRange(start: final s, end: final e) =>
          'Range { start: ${debugEscape(s)}, end: ${debugEscape(e)} }',
        MatcherAnyOfClasses(classes: final c) =>
          'AnyOfClasses([${c.map(debugEscape).join(', ')}])',
        MatcherLookahead(nested: final n) => 'Lookahead(${n.debugString})',
      };

  @override
  String toString() => debugString;
}

/// Match one literal event or code point.
final class MatcherLiteral extends MatcherDefinition {
  const MatcherLiteral(this.value);

  /// The literal to match.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is MatcherLiteral && other.value == value;

  @override
  int get hashCode => Object.hash('literal', value);
}

/// Match end-of-input.
final class MatcherEof extends MatcherDefinition {
  const MatcherEof();

  @override
  bool operator ==(Object other) => other is MatcherEof;

  @override
  int get hashCode => 'eof'.hashCode;
}

/// Match any non-EOF input.
final class MatcherAnything extends MatcherDefinition {
  const MatcherAnything();

  @override
  bool operator ==(Object other) => other is MatcherAnything;

  @override
  int get hashCode => 'anything'.hashCode;
}

/// Match one named input class.
final class MatcherClass extends MatcherDefinition {
  const MatcherClass(this.name);

  /// The class to match.
  final String name;

  @override
  bool operator ==(Object other) => other is MatcherClass && other.name == name;

  @override
  int get hashCode => Object.hash('class', name);
}

/// Match any character from a one-of set.
final class MatcherOneOf extends MatcherDefinition {
  const MatcherOneOf(this.values);

  /// The set to match one character from.
  final String values;

  @override
  bool operator ==(Object other) =>
      other is MatcherOneOf && other.values == values;

  @override
  int get hashCode => Object.hash('oneOf', values);
}

/// Match any character in the inclusive range.
final class MatcherRange extends MatcherDefinition {
  const MatcherRange({required this.start, required this.end});

  /// Inclusive range start (exactly one scalar when executed).
  final String start;

  /// Inclusive range end (exactly one scalar when executed).
  final String end;

  @override
  bool operator ==(Object other) =>
      other is MatcherRange && other.start == start && other.end == end;

  @override
  int get hashCode => Object.hash('range', start, end);
}

/// Match any member of the listed named classes.
final class MatcherAnyOfClasses extends MatcherDefinition {
  const MatcherAnyOfClasses(this.classes);

  /// The classes to match.
  final List<String> classes;

  @override
  bool operator ==(Object other) =>
      other is MatcherAnyOfClasses && _listEquals(other.classes, classes);

  @override
  int get hashCode => Object.hash('anyOfClasses', Object.hashAll(classes));
}

/// Match only if the nested matcher succeeds without consuming input.
final class MatcherLookahead extends MatcherDefinition {
  const MatcherLookahead(this.nested);

  /// The nested matcher.
  final MatcherDefinition nested;

  @override
  bool operator ==(Object other) =>
      other is MatcherLookahead && other.nested == nested;

  @override
  int get hashCode => Object.hash('lookahead', nested);
}

/// Named reusable input matcher.
class InputDefinition {
  const InputDefinition({required this.id, required this.matcher});

  /// Stable input class identifier.
  final String id;

  /// Matcher definition lowered from the authoring surface.
  final MatcherDefinition matcher;

  @override
  bool operator ==(Object other) {
    return other is InputDefinition &&
        other.id == id &&
        other.matcher == matcher;
  }

  @override
  int get hashCode => Object.hash(id, matcher);

  @override
  String toString() => 'InputDefinition(id: $id, matcher: $matcher)';
}

/// Named runtime storage slot declared by a lexer-profile definition.
class RegisterDefinition {
  const RegisterDefinition({required this.id, required this.typeName});

  /// Stable register identifier.
  final String id;

  /// Portable register type name.
  final String typeName;

  @override
  bool operator ==(Object other) {
    return other is RegisterDefinition &&
        other.id == id &&
        other.typeName == typeName;
  }

  @override
  int get hashCode => Object.hash(id, typeName);

  @override
  String toString() => 'RegisterDefinition(id: $id, typeName: $typeName)';
}

/// Named guard declaration used by transitions.
class GuardDefinition {
  const GuardDefinition({required this.id});

  /// Stable guard identifier.
  final String id;

  @override
  bool operator ==(Object other) => other is GuardDefinition && other.id == id;

  @override
  int get hashCode => Object.hash('guard', id);

  @override
  String toString() => 'GuardDefinition(id: $id)';
}

/// Build-time fixture embedded in a lexer-profile definition.
class FixtureDefinition {
  const FixtureDefinition({
    required this.name,
    required this.input,
    this.tokens = const [],
  });

  /// Stable fixture identifier.
  final String name;

  /// Input text to feed into the lexer.
  final String input;

  /// Expected token summaries.
  final List<String> tokens;

  @override
  bool operator ==(Object other) {
    return other is FixtureDefinition &&
        other.name == name &&
        other.input == input &&
        _listEquals(other.tokens, tokens);
  }

  @override
  int get hashCode => Object.hash(name, input, Object.hashAll(tokens));

  @override
  String toString() =>
      'FixtureDefinition(name: $name, input: $input, tokens: $tokens)';
}

/// A state entry in the typed definition layer.
class StateDefinition {
  const StateDefinition({
    required this.id,
    this.initial = false,
    this.accepting = false,
    this.finalState = false,
    this.externalEntry = false,
  });

  /// Stable state identifier.
  final String id;

  /// Whether this state is the initial state.
  final bool initial;

  /// Whether this state is accepting for language-recognition machines.
  final bool accepting;

  /// Whether this state is terminal for statechart-style machines.
  final bool finalState;

  /// Whether external callers may enter this state directly.
  final bool externalEntry;

  /// Copy with selectively replaced fields.
  StateDefinition copyWith({
    String? id,
    bool? initial,
    bool? accepting,
    bool? finalState,
    bool? externalEntry,
  }) {
    return StateDefinition(
      id: id ?? this.id,
      initial: initial ?? this.initial,
      accepting: accepting ?? this.accepting,
      finalState: finalState ?? this.finalState,
      externalEntry: externalEntry ?? this.externalEntry,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is StateDefinition &&
        other.id == id &&
        other.initial == initial &&
        other.accepting == accepting &&
        other.finalState == finalState &&
        other.externalEntry == externalEntry;
  }

  @override
  int get hashCode =>
      Object.hash(id, initial, accepting, finalState, externalEntry);

  @override
  String toString() =>
      'StateDefinition(id: $id, initial: $initial, accepting: $accepting, '
      'finalState: $finalState, externalEntry: $externalEntry)';
}

/// A transition entry in the typed definition layer.
class TransitionDefinition {
  const TransitionDefinition({
    required this.from,
    required this.on,
    required this.to,
    this.matcher,
    this.guard,
    this.stackPop,
    this.stackPush = const [],
    this.actions = const [],
    this.consume = true,
  });

  /// Source state.
  final String from;

  /// Input event. `null` represents epsilon in the in-memory model.
  final String? on;

  /// Typed matcher lowered from profile-specific authoring formats.
  final MatcherDefinition? matcher;

  /// Target states. DFA/PDA transitions use one target; NFA may use many.
  final List<String> to;

  /// Optional named guard call.
  final String? guard;

  /// PDA stack symbol that must be read/popped.
  final String? stackPop;

  /// PDA stack symbols to push, ordered deepest-to-topmost.
  final List<String> stackPush;

  /// Portable effect/action identifiers executed when this transition fires.
  final List<String> actions;

  /// Whether this transition consumes the current input symbol.
  final bool consume;

  /// Copy with selectively replaced fields. Nullable fields use [_keep] to
  /// distinguish "unchanged" from "set to null".
  TransitionDefinition copyWith({
    String? from,
    Object? on = _keep,
    List<String>? to,
    Object? matcher = _keep,
    Object? guard = _keep,
    Object? stackPop = _keep,
    List<String>? stackPush,
    List<String>? actions,
    bool? consume,
  }) {
    return TransitionDefinition(
      from: from ?? this.from,
      on: on == _keep ? this.on : on as String?,
      to: to ?? this.to,
      matcher: matcher == _keep ? this.matcher : matcher as MatcherDefinition?,
      guard: guard == _keep ? this.guard : guard as String?,
      stackPop: stackPop == _keep ? this.stackPop : stackPop as String?,
      stackPush: stackPush ?? this.stackPush,
      actions: actions ?? this.actions,
      consume: consume ?? this.consume,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is TransitionDefinition &&
        other.from == from &&
        other.on == on &&
        other.matcher == matcher &&
        _listEquals(other.to, to) &&
        other.guard == guard &&
        other.stackPop == stackPop &&
        _listEquals(other.stackPush, stackPush) &&
        _listEquals(other.actions, actions) &&
        other.consume == consume;
  }

  @override
  int get hashCode => Object.hash(
        from,
        on,
        matcher,
        Object.hashAll(to),
        guard,
        stackPop,
        Object.hashAll(stackPush),
        Object.hash(Object.hashAll(actions), consume),
      );

  @override
  String toString() =>
      'TransitionDefinition(from: $from, on: $on, to: $to, consume: $consume)';
}

/// Canonical typed state-machine definition.
class StateMachineDefinition {
  const StateMachineDefinition({
    required this.name,
    required this.kind,
    this.version,
    this.profile,
    this.runtimeMin,
    this.alphabet = const [],
    this.stackAlphabet = const [],
    this.initial,
    this.done,
    this.initialStack,
    this.includes = const [],
    this.tokens = const [],
    this.inputs = const [],
    this.registers = const [],
    this.guards = const [],
    this.fixtures = const [],
    this.states = const [],
    this.transitions = const [],
  });

  /// Human-readable machine name.
  final String name;

  /// Optional authoring artifact version.
  final String? version;

  /// Optional profile identifier layered on top of the base format.
  final String? profile;

  /// Machine family.
  final MachineKind kind;

  /// Minimum runtime capability string needed by this definition.
  final String? runtimeMin;

  /// Input alphabet.
  final List<String> alphabet;

  /// Stack alphabet for PDA definitions.
  final List<String> stackAlphabet;

  /// Initial state.
  final String? initial;

  /// Terminal EOF state for lexer-profile documents.
  final String? done;

  /// Initial stack marker for PDA definitions.
  final String? initialStack;

  /// Build-time include paths.
  final List<String> includes;

  /// Token declarations for lexer-profile documents.
  final List<TokenDefinition> tokens;

  /// Named input classes for lexer-profile documents.
  final List<InputDefinition> inputs;

  /// Register declarations for lexer-profile documents.
  final List<RegisterDefinition> registers;

  /// Guard declarations shared by transitions.
  final List<GuardDefinition> guards;

  /// Inline fixtures for build-time smoke tests.
  final List<FixtureDefinition> fixtures;

  /// State declarations.
  final List<StateDefinition> states;

  /// Transition declarations.
  final List<TransitionDefinition> transitions;

  /// Copy with selectively replaced fields. Nullable fields use [_keep] to
  /// distinguish "unchanged" from "set to null".
  StateMachineDefinition copyWith({
    String? name,
    MachineKind? kind,
    Object? version = _keep,
    Object? profile = _keep,
    Object? runtimeMin = _keep,
    List<String>? alphabet,
    List<String>? stackAlphabet,
    Object? initial = _keep,
    Object? done = _keep,
    Object? initialStack = _keep,
    List<String>? includes,
    List<TokenDefinition>? tokens,
    List<InputDefinition>? inputs,
    List<RegisterDefinition>? registers,
    List<GuardDefinition>? guards,
    List<FixtureDefinition>? fixtures,
    List<StateDefinition>? states,
    List<TransitionDefinition>? transitions,
  }) {
    return StateMachineDefinition(
      name: name ?? this.name,
      kind: kind ?? this.kind,
      version: version == _keep ? this.version : version as String?,
      profile: profile == _keep ? this.profile : profile as String?,
      runtimeMin: runtimeMin == _keep ? this.runtimeMin : runtimeMin as String?,
      alphabet: alphabet ?? this.alphabet,
      stackAlphabet: stackAlphabet ?? this.stackAlphabet,
      initial: initial == _keep ? this.initial : initial as String?,
      done: done == _keep ? this.done : done as String?,
      initialStack:
          initialStack == _keep ? this.initialStack : initialStack as String?,
      includes: includes ?? this.includes,
      tokens: tokens ?? this.tokens,
      inputs: inputs ?? this.inputs,
      registers: registers ?? this.registers,
      guards: guards ?? this.guards,
      fixtures: fixtures ?? this.fixtures,
      states: states ?? this.states,
      transitions: transitions ?? this.transitions,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is StateMachineDefinition &&
        other.name == name &&
        other.kind == kind &&
        other.version == version &&
        other.profile == profile &&
        other.runtimeMin == runtimeMin &&
        _listEquals(other.alphabet, alphabet) &&
        _listEquals(other.stackAlphabet, stackAlphabet) &&
        other.initial == initial &&
        other.done == done &&
        other.initialStack == initialStack &&
        _listEquals(other.includes, includes) &&
        _listEquals(other.tokens, tokens) &&
        _listEquals(other.inputs, inputs) &&
        _listEquals(other.registers, registers) &&
        _listEquals(other.guards, guards) &&
        _listEquals(other.fixtures, fixtures) &&
        _listEquals(other.states, states) &&
        _listEquals(other.transitions, transitions);
  }

  @override
  int get hashCode => Object.hash(
        name,
        kind,
        Object.hash(version, profile, runtimeMin),
        Object.hashAll(alphabet),
        Object.hashAll(stackAlphabet),
        Object.hash(
          initial,
          done,
          initialStack,
          Object.hashAll(includes),
          Object.hashAll(tokens),
        ),
        Object.hash(
          Object.hashAll(inputs),
          Object.hashAll(registers),
          Object.hashAll(guards),
          Object.hashAll(fixtures),
          Object.hashAll(states),
        ),
        Object.hashAll(transitions),
      );

  @override
  String toString() =>
      'StateMachineDefinition(name: $name, kind: ${kind.asString})';
}

/// Sentinel distinguishing "keep" from "set null" in [copyWith].
const Object _keep = Object();

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Rust `{:?}` string escaping (best-effort on exotic scalars).
String debugEscape(String s) {
  final out = StringBuffer('"');
  for (final unit in s.codeUnits) {
    switch (unit) {
      case 0x22:
        out.write(r'\"');
      case 0x5c:
        out.write(r'\\');
      case 0x0a:
        out.write(r'\n');
      case 0x0d:
        out.write(r'\r');
      case 0x09:
        out.write(r'\t');
      case 0x00:
        out.write(r'\0');
      default:
        if (unit < 0x20 || unit == 0x7f) {
          out.write('\\u{${unit.toRadixString(16)}}');
        } else {
          out.writeCharCode(unit);
        }
    }
  }
  out.write('"');
  return out.toString();
}
