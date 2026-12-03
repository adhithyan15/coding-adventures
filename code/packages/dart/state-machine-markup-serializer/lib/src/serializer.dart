/// State Machine Markup serialization for typed state-machine
/// definitions: turning a [StateMachineDefinition] into deterministic
/// `.states.toml` text.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';

/// The current State Machine Markup document version.
const String stateMachineMarkupFormat = 'state-machine/v1';

/// Render a typed state-machine definition as State Machine Markup v1.
String toStatesToml(StateMachineDefinition definition) {
  return _renderStatesToml(definition);
}

/// Convenience extension for serializing typed definitions.
extension StateMachineMarkupSerializer on StateMachineDefinition {
  /// Render this definition as deterministic TOML-compatible
  /// `.states.toml` text.
  String toStatesToml() => _renderStatesToml(this);
}

String _renderStatesToml(StateMachineDefinition definition) {
  final lines = <String>[
    'format = ${_tomlString(stateMachineMarkupFormat)}',
    'name = ${_tomlString(definition.name)}',
    'kind = ${_tomlString(definition.kind.asString)}',
  ];
  final initial = definition.initial;
  if (initial != null) {
    lines.add('initial = ${_tomlString(initial)}');
  }
  if (definition.alphabet.isNotEmpty) {
    lines.add('alphabet = ${_tomlArray(definition.alphabet)}');
  }
  if (definition.stackAlphabet.isNotEmpty) {
    lines.add('stack_alphabet = ${_tomlArray(definition.stackAlphabet)}');
  }
  final initialStack = definition.initialStack;
  if (initialStack != null) {
    lines.add('initial_stack = ${_tomlString(initialStack)}');
  }

  final states = definition.states.toList()
    ..sort((a, b) => compareStrings(a.id, b.id));
  for (final state in states) {
    lines.add('');
    lines.add('[[states]]');
    lines.add('id = ${_tomlString(state.id)}');
    if (state.initial) lines.add('initial = true');
    if (state.accepting) lines.add('accepting = true');
    if (state.finalState) lines.add('final = true');
    if (state.externalEntry) lines.add('external_entry = true');
  }

  final transitions = definition.transitions.toList()
    ..sort(_compareTransitions);
  for (final transition in transitions) {
    lines.add('');
    lines.add('[[transitions]]');
    lines.add('from = ${_tomlString(transition.from)}');
    lines.add('on = ${_tomlString(transition.on ?? 'epsilon')}');
    if (transition.to.length == 1) {
      lines.add('to = ${_tomlString(transition.to.single)}');
    } else {
      lines.add('to = ${_tomlArray(transition.to)}');
    }
    final stackPop = transition.stackPop;
    if (stackPop != null) {
      lines.add('stack_pop = ${_tomlString(stackPop)}');
    }
    if (transition.stackPush.isNotEmpty || stackPop != null) {
      lines.add('stack_push = ${_tomlArray(transition.stackPush)}');
    }
    if (transition.actions.isNotEmpty) {
      lines.add('actions = ${_tomlArray(transition.actions)}');
    }
    if (!transition.consume) {
      lines.add('consume = false');
    }
  }

  lines.add('');
  return lines.join('\n');
}

/// Tuple order: from, on-or-"", to, stackPop, stackPush, actions, consume.
int _compareTransitions(TransitionDefinition a, TransitionDefinition b) {
  var c = compareStrings(a.from, b.from);
  if (c != 0) return c;
  c = compareStrings(a.on ?? '', b.on ?? '');
  if (c != 0) return c;
  c = _compareLists(a.to, b.to);
  if (c != 0) return c;
  c = _compareOptionals(a.stackPop, b.stackPop);
  if (c != 0) return c;
  c = _compareLists(a.stackPush, b.stackPush);
  if (c != 0) return c;
  c = _compareLists(a.actions, b.actions);
  if (c != 0) return c;
  if (a.consume == b.consume) return 0;
  return a.consume ? 1 : -1;
}

/// Lexicographic order, shorter-prefix first.
int _compareLists(List<String> a, List<String> b) {
  for (var i = 0; i < a.length && i < b.length; i++) {
    final c = compareStrings(a[i], b[i]);
    if (c != 0) return c;
  }
  return a.length.compareTo(b.length);
}

/// Null sorts before any value.
int _compareOptionals(String? a, String? b) {
  if (a == null || b == null) {
    if (a == b) return 0;
    // if/else (not a ternary): the VM misattributes single-line
    // ternary arms in coverage.
    if (a == null) return -1;
    return 1;
  }
  return compareStrings(a, b);
}

String _tomlArray(List<String> values) {
  return '[${values.map(_tomlString).join(', ')}]';
}

String _tomlString(String value) {
  final out = StringBuffer('"');
  for (final ch in value.runes) {
    switch (ch) {
      case 0x5c:
        out.write(r'\\');
      case 0x22:
        out.write(r'\"');
      case 0x0a:
        out.write(r'\n');
      case 0x0d:
        out.write(r'\r');
      case 0x09:
        out.write(r'\t');
      case 0x08:
        out.write(r'\b');
      case 0x0c:
        out.write(r'\f');
      default:
        if (ch < 0x20 || (ch >= 0x7f && ch <= 0x9f)) {
          out.write(
              '\\u{${ch.toRadixString(16).padLeft(4, '0').toUpperCase()}}');
        } else {
          out.writeCharCode(ch);
        }
    }
  }
  out.write('"');
  return out.toString();
}
