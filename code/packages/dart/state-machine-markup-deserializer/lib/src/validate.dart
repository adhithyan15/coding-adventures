/// Phase 1 validation of typed state-machine definitions.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';

import 'errors.dart';

/// Validate a typed definition using the phase 1 DFA, NFA, PDA, and
/// transducer rules.
void validateDefinition(StateMachineDefinition definition) {
  final profile = definition.profile;
  if (profile != null) {
    if (profile == 'lexer/v1') {
      if (definition.kind != MachineKind.transducer) {
        throw MarkupProfileKindMismatch(
            profile: 'lexer/v1', kind: definition.kind.asString);
      }
    } else {
      throw MarkupUnknownProfile(profile: profile);
    }
  }

  switch (definition.kind) {
    case MachineKind.dfa:
    case MachineKind.nfa:
    case MachineKind.pda:
    case MachineKind.transducer:
      break;
    default:
      throw MarkupUnsupportedKind(kind: definition.kind.asString);
  }

  if (definition.name.isEmpty) {
    throw MarkupEmptyIdentifier(field: 'name');
  }
  _ensureUniqueValues('alphabet', definition.alphabet);
  _ensureUniqueValues('stack_alphabet', definition.stackAlphabet);

  final stateIds = <String>{};
  final flaggedInitials = <String>[];
  for (final state in definition.states) {
    if (state.id.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'states.id');
    }
    if (!stateIds.add(state.id)) {
      throw MarkupDuplicateState(id: state.id);
    }
    if (state.initial) flaggedInitials.add(state.id);
  }

  final initial = definition.initial;
  if (initial == null) {
    throw const MarkupMissingInitial();
  }
  if (!stateIds.contains(initial)) {
    throw MarkupUnknownState(field: 'initial', state: initial);
  }
  if (flaggedInitials.isEmpty) {
    throw const MarkupMissingInitial();
  }
  if (flaggedInitials.length == 1) {
    if (flaggedInitials.single != initial) {
      throw MarkupInitialMismatch(root: initial, state: flaggedInitials.single);
    }
  } else {
    throw MarkupMultipleInitialStates(states: List<String>.of(flaggedInitials));
  }

  final alphabet = definition.alphabet.toSet();
  final stackAlphabet = definition.stackAlphabet.toSet();
  final dfaKeys = <(String, String)>{};

  if (definition.kind != MachineKind.pda &&
      (definition.stackAlphabet.isNotEmpty ||
          definition.initialStack != null)) {
    throw MarkupUnsupportedKind(
        kind: '${definition.kind.asString} stack fields');
  }
  if (definition.kind == MachineKind.pda) {
    final initialStack = definition.initialStack;
    if (initialStack == null) {
      throw const MarkupMissingInitialStack();
    }
    if (!stackAlphabet.contains(initialStack)) {
      throw MarkupUnknownStackSymbol(
          field: 'initial_stack', symbol: initialStack);
    }
  }

  for (final transition in definition.transitions) {
    if (transition.from.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'transitions.from');
    }
    if (!stateIds.contains(transition.from)) {
      throw MarkupUnknownState(
          field: 'transitions.from', state: transition.from);
    }
    if (transition.to.isEmpty) {
      throw MarkupEmptyTargets(from: transition.from);
    }
    for (final target in transition.to) {
      if (target.isEmpty) {
        throw MarkupEmptyIdentifier(field: 'transitions.to');
      }
      if (!stateIds.contains(target)) {
        throw MarkupUnknownState(field: 'transitions.to', state: target);
      }
    }
    if (transition.on != null && transition.matcher != null) {
      throw MarkupConflictingTransitionMatchers(from: transition.from);
    }
    final event = transition.on;
    if (event != null) {
      final transducerBuiltin = _isTransducerBuiltin(definition.kind, event);
      final matcherMissing = transition.matcher == null;
      final unknownEvent = !alphabet.contains(event);
      if (!transducerBuiltin && matcherMissing && unknownEvent) {
        throw MarkupUnknownAlphabetSymbol(symbol: event);
      }
    }
    if (definition.kind != MachineKind.transducer &&
        (transition.actions.isNotEmpty || !transition.consume)) {
      throw MarkupUnsupportedKind(
          kind: '${definition.kind.asString} transition effects');
    }

    switch (definition.kind) {
      case MachineKind.dfa:
        _validateDfaTransition(transition, dfaKeys);
      case MachineKind.nfa:
        _validateNfaTransition(transition);
      case MachineKind.pda:
        _validatePdaTransition(transition, stackAlphabet);
      case MachineKind.transducer:
        _validateTransducerTransition(transition);
      default:
        // Defensive: unsupported kinds return above.
        // coverage:ignore-start
        throw StateError('unreachable: kinds checked above');
      // coverage:ignore-end
    }
  }

  if (definition.profile == 'lexer/v1') {
    _validateLexerProfile(definition, stateIds);
  }
}

/// Validate the lexer/v1 profile layers of a transducer definition.
void _validateLexerProfile(
    StateMachineDefinition definition, Set<String> stateIds) {
  final tokenNames = <String>{};
  for (final token in definition.tokens) {
    if (token.name.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'tokens.name');
    }
    if (!tokenNames.add(token.name)) {
      throw MarkupDuplicateToken(id: token.name);
    }
    final fieldNames = <String>{};
    for (final field in token.fields) {
      if (field.isEmpty) {
        throw MarkupEmptyIdentifier(field: 'tokens.fields');
      }
      if (!fieldNames.add(field)) {
        throw MarkupDuplicateTokenField(token: token.name, field: field);
      }
    }
  }

  final inputIds = <String>{};
  for (final input in definition.inputs) {
    if (input.id.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'inputs.id');
    }
    if (!inputIds.add(input.id)) {
      throw MarkupDuplicateInput(id: input.id);
    }
  }

  final registerIds = <String>{};
  for (final register in definition.registers) {
    if (register.id.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'registers.id');
    }
    if (register.typeName.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'registers.type');
    }
    if (!registerIds.add(register.id)) {
      throw MarkupDuplicateRegister(id: register.id);
    }
  }

  final guardIds = <String>{};
  for (final guard in definition.guards) {
    if (guard.id.isEmpty) {
      throw MarkupEmptyIdentifier(field: 'guards.id');
    }
    if (!guardIds.add(guard.id)) {
      throw MarkupDuplicateGuard(id: guard.id);
    }
  }

  final done = definition.done;
  if (done != null) {
    if (!stateIds.contains(done)) {
      throw MarkupUnknownState(field: 'done', state: done);
    }
    final isFinal = definition.states
        .where((state) => state.id == done)
        .map((state) => state.finalState)
        .firstWhere((_) => true, orElse: () => false);
    if (!isFinal) {
      throw MarkupDoneStateNotFinal(state: done);
    }
  }

  for (final input in definition.inputs) {
    _validateMatcher(input.matcher, inputIds, 'inputs.${input.id}');
  }
  for (final transition in definition.transitions) {
    final matcher = transition.matcher;
    if (matcher != null) {
      _validateMatcher(
          matcher, inputIds, 'transitions.from=${transition.from}');
    }
    final guard = transition.guard;
    if (guard != null && !guardIds.contains(guard)) {
      throw MarkupUnknownGuard(id: guard);
    }
    for (final action in transition.actions) {
      _validateAction(action, tokenNames);
    }
  }
}

/// Validate one matcher against the declared input classes.
void _validateMatcher(
    MatcherDefinition matcher, Set<String> inputIds, String context) {
  switch (matcher) {
    case MatcherLiteral(value: final value):
      if (value.isEmpty) {
        throw MarkupInvalidMatcher(
            context: context, message: 'literal matcher must not be empty');
      }
    case MatcherEof():
    case MatcherAnything():
      break;
    case MatcherClass(name: final id):
      if (!inputIds.contains(id)) {
        throw MarkupUnknownInputClass(id: id);
      }
    case MatcherOneOf(values: final value):
      if (value.isEmpty) {
        throw MarkupInvalidMatcher(
            context: context, message: '`one_of` must not be empty');
      }
    case MatcherRange(start: final start, end: final end):
      if (start.isEmpty || end.isEmpty) {
        throw MarkupInvalidMatcher(
            context: context, message: '`range` requires two non-empty bounds');
      }
    case MatcherAnyOfClasses(classes: final ids):
      if (ids.isEmpty) {
        throw MarkupInvalidMatcher(
            context: context, message: '`any_of_classes` must not be empty');
      }
      for (final id in ids) {
        if (!inputIds.contains(id)) {
          throw MarkupUnknownInputClass(id: id);
        }
      }
    case MatcherLookahead(nested: final inner):
      _validateMatcher(inner, inputIds, context);
  }
}

/// The bare action verbs valid in any lexer profile.
const Set<String> _bareActions = {
  'flush_text',
  'emit_current_as_text',
  'append_text_replacement',
  'append_attribute_value_replacement',
  'append_tag_name_replacement',
  'append_attribute_name_replacement',
  'append_comment_replacement',
  'convert_temporary_buffer_to_comment',
  'finalize_processing_instruction_target',
  'append_doctype_name_replacement',
  'append_doctype_public_identifier_replacement',
  'append_doctype_system_identifier_replacement',
  'create_start_tag',
  'create_end_tag',
  'create_comment',
  'create_doctype',
  'start_attribute',
  'commit_attribute',
  'commit_attribute_dedup',
  'mark_self_closing',
  'mark_force_quirks',
  'set_doctype_public_identifier_empty',
  'set_doctype_system_identifier_empty',
  'clear_temporary_buffer',
  'append_temporary_buffer_to_text',
  'append_temporary_buffer_to_attribute_value',
  'append_numeric_character_reference_to_text',
  'append_numeric_character_reference_to_attribute_value',
  'append_named_character_reference_to_text',
  'append_named_character_reference_to_attribute_value',
  'append_named_character_reference_or_temporary_buffer_to_text',
  'append_named_character_reference_or_temporary_buffer_to_attribute_value',
  'recover_named_character_reference_to_text',
  'recover_named_character_reference_to_attribute_value',
  'discard_current_token',
  'switch_to_return_state',
  'emit_rcdata_end_tag_or_text',
  'emit_rcdata_end_tag_with_trailing_solidus_or_text',
  'emit_rcdata_end_tag_with_whitespace_or_text',
  'emit_rcdata_end_tag_with_attributes_or_text',
  'emit_current_token',
};

/// The exact `name(arg)` actions valid in any lexer profile.
const Set<String> _exactActions = {
  'append_tag_name(current)',
  'append_tag_name(current_lowercase)',
  'append_attribute_name(current)',
  'append_attribute_name(current_lowercase)',
  'append_attribute_value(current)',
  'append_comment(current)',
  'append_comment(current_lowercase)',
  'append_processing_instruction_data(current)',
  'append_doctype_name(current)',
  'append_doctype_name(current_lowercase)',
  'append_doctype_public_identifier(current)',
  'append_doctype_system_identifier(current)',
  'append_temporary_buffer(current)',
  'append_temporary_buffer(current_lowercase)',
};

/// Prefix-callable action verbs (any parenthesized argument).
const List<String> _prefixActions = [
  'append_text(',
  'append_attribute_name(',
  'append_attribute_value(',
  'append_comment(',
  'append_processing_instruction_data(',
  'append_doctype_name(',
  'append_doctype_public_identifier(',
  'append_doctype_system_identifier(',
  'append_temporary_buffer(',
  'parse_error(',
  'parse_error_if_appropriate_end_tag(',
  'set_return_state(',
  'switch_to(',
  'set_text(',
];

/// Validate one portable action name.
void _validateAction(String action, Set<String> tokenNames) {
  if (_bareActions.contains(action) || _exactActions.contains(action)) {
    return;
  }
  for (final prefix in _prefixActions) {
    if (action.startsWith(prefix) && action.endsWith(')')) {
      return;
    }
  }
  if (action.startsWith('switch_to_if_temporary_buffer_equals(') &&
      action.endsWith(')')) {
    final args =
        _callArguments(action, 'switch_to_if_temporary_buffer_equals(');
    if (args.length == 3 && args.every((part) => part.isNotEmpty)) {
      return;
    }
  }
  if (action.startsWith('switch_to_if_appropriate_end_tag(') &&
      action.endsWith(')')) {
    final args = _callArguments(action, 'switch_to_if_appropriate_end_tag(');
    if (args.length == 2 && args.every((part) => part.isNotEmpty)) {
      return;
    }
  }
  if (action.startsWith('emit(') && action.endsWith(')')) {
    final token = _stripCall(action, 'emit(').trim();
    if (tokenNames.contains(token)) {
      return;
    }
    throw MarkupUnknownToken(id: token);
  }
  if (action == 'clear_text') {
    return;
  }
  throw MarkupUnknownAction(action: action);
}

/// The inner text of a `name(...)` action call, with all repeated
/// prefix and `)` affixes stripped (like Rust's trim_start/trim_end_matches).
String _stripCall(String action, String prefix) {
  var args = action;
  while (args.startsWith(prefix)) {
    args = args.substring(prefix.length);
  }
  while (args.endsWith(')')) {
    args = args.substring(0, args.length - 1);
  }
  return args;
}

/// The comma-separated arguments of a `name(...)` action call.
List<String> _callArguments(String action, String prefix) {
  return _stripCall(action, prefix)
      .split(',')
      .map((part) => part.trim())
      .toList();
}

/// Validate one DFA transition (model layer).
void _validateDfaTransition(
    TransitionDefinition transition, Set<(String, String)> dfaKeys) {
  final event = transition.on;
  if (event == null) {
    throw MarkupDfaEpsilon(from: transition.from);
  }
  if (transition.to.length != 1) {
    throw MarkupMultipleTargets(kind: 'DFA', from: transition.from, on: event);
  }
  if (transition.stackPop != null || transition.stackPush.isNotEmpty) {
    throw MarkupStackEffectOnNonPda(from: transition.from);
  }
  final key = (transition.from, event);
  if (!dfaKeys.add(key)) {
    throw MarkupDuplicateDfaTransition(from: transition.from, on: event);
  }
}

/// Validate one NFA transition (model layer).
void _validateNfaTransition(TransitionDefinition transition) {
  if (transition.stackPop != null || transition.stackPush.isNotEmpty) {
    throw MarkupStackEffectOnNonPda(from: transition.from);
  }
}

/// Validate one PDA transition (model layer).
void _validatePdaTransition(
    TransitionDefinition transition, Set<String> stackAlphabet) {
  final eventLabel = transition.on ?? 'epsilon';
  if (transition.to.length != 1) {
    throw MarkupMultipleTargets(
        kind: 'PDA', from: transition.from, on: eventLabel);
  }
  final stackPop = transition.stackPop;
  if (stackPop == null) {
    throw MarkupMissingStackPop(
        from: transition.from, on: transition.on ?? 'epsilon');
  }
  if (!stackAlphabet.contains(stackPop)) {
    throw MarkupUnknownStackSymbol(field: 'stack_pop', symbol: stackPop);
  }
  for (final symbol in transition.stackPush) {
    if (!stackAlphabet.contains(symbol)) {
      throw MarkupUnknownStackSymbol(field: 'stack_push', symbol: symbol);
    }
  }
}

/// Validate one transducer transition (model layer).
void _validateTransducerTransition(TransitionDefinition transition) {
  final on = transition.on;
  final matcher = transition.matcher;
  final bool isEof;
  if (on != null) {
    isEof = on == endInput;
  } else if (matcher is MatcherEof) {
    isEof = true;
  } else if (matcher != null) {
    isEof = false;
  } else {
    throw MarkupMissingTransducerMatcher(from: transition.from);
  }
  if (transition.to.length != 1) {
    throw MarkupInvalidTransducerTargetCount(from: transition.from);
  }
  if (transition.stackPop != null || transition.stackPush.isNotEmpty) {
    throw MarkupStackEffectOnNonPda(from: transition.from);
  }
  if (isEof && transition.consume) {
    throw MarkupConsumingEndTransition(from: transition.from);
  }
}

/// Whether [event] bypasses alphabet membership (transducer sentinels).
bool _isTransducerBuiltin(MachineKind kind, String event) {
  return kind == MachineKind.transducer && _isBuiltinEvent(event);
}

/// Whether [event] is a transducer sentinel.
bool _isBuiltinEvent(String event) {
  return event == anyInput || event == endInput;
}

/// Check array entries for emptiness and duplicates.
void _ensureUniqueValues(String field, List<String> values) {
  final seen = <String>{};
  for (final value in values) {
    if (value.isEmpty) {
      throw MarkupEmptyIdentifier(field: field);
    }
    if (!seen.add(value)) {
      throw MarkupDuplicateArrayValue(field: field, value: value);
    }
  }
}
