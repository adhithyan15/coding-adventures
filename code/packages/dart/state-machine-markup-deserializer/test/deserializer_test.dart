/// Mirror of the reference `toml_test` integration suite.
library;

import 'dart:io';

import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:coding_adventures_state_machine_markup_deserializer/state_machine_markup_deserializer.dart'
    hide stateMachineMarkupFormat;
import 'package:coding_adventures_state_machine_markup_serializer/state_machine_markup_serializer.dart';
import 'package:test/test.dart';

/// Parse [source], expecting failure, and return the error.
StateMachineMarkupError failsParsing(String source) {
  try {
    fromStatesToml(source);
  } on StateMachineMarkupError catch (e) {
    return e;
  }
  fail('expected StateMachineMarkupError');
}

/// Validate [definition], expecting failure, and return the error.
StateMachineMarkupError failsValidating(StateMachineDefinition definition) {
  try {
    validateDefinition(definition);
  } on StateMachineMarkupError catch (e) {
    return e;
  }
  fail('expected StateMachineMarkupError');
}

StateMachineDefinition minimalDfaDefinition() {
  return StateMachineDefinition(
    name: 'm',
    kind: MachineKind.dfa,
    initial: 'q0',
    alphabet: ['a'],
    states: [const StateDefinition(id: 'q0', initial: true)],
    transitions: [
      const TransitionDefinition(from: 'q0', on: 'a', to: ['q0']),
    ],
  );
}

String minimalDfaSource(String extra) {
  return '''
format = "state-machine/v1"
name = "machine"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

$extra
''';
}

void main() {
  test('dfa_serializer_output_round_trips_through_deserializer', () {
    final dfa = DFA(
      <String>{'locked', 'unlocked'},
      <String>{'coin', 'push'},
      <String, String>{
        transitionKey('locked', 'coin'): 'unlocked',
        transitionKey('locked', 'push'): 'locked',
        transitionKey('unlocked', 'coin'): 'unlocked',
        transitionKey('unlocked', 'push'): 'locked',
      },
      'locked',
      <String>{'unlocked'},
    );

    final definition = dfa.toDefinition('turnstile');
    final toml = definition.toStatesToml();
    final parsed = fromStatesToml(toml);
    final imported = DFA.fromDefinition(parsed);

    expect(parsed.toStatesToml(), toml);
    expect(imported.accepts(['coin']), isTrue);
  });

  test('lexer_profile_html_skeleton_toml_parses_into_typed_definition', () {
    final source = File('test/fixtures/html-skeleton.lexer.states.toml')
        .readAsStringSync();
    final definition = fromStatesToml(source);

    expect(definition.profile, 'lexer/v1');
    expect(definition.version, '0.1.0');
    expect(definition.runtimeMin, 'state-machine-tokenizer/0.1');
    expect(definition.done, 'done');
    expect(definition.tokens.map((token) => token.name).toList(),
        ['Text', 'StartTag', 'EndTag', 'EOF']);
    expect(
        definition.registers
            .map((register) => (register.id, register.typeName))
            .toList(),
        [('text_buffer', 'string'), ('current_token', 'token?')]);
    expect(definition.fixtures, hasLength(2));

    final first = definition.transitions.first;
    expect(first.from, 'data');
    expect(first.on, isNull);
    expect(first.matcher, const MatcherDefinition.literal('<'));

    final eof = definition.transitions.firstWhere(
        (transition) => transition.matcher == const MatcherDefinition.eof());
    expect(eof.on, isNull);
    expect(eof.consume, isFalse);
  });

  test('lexer_profile_html1_toml_parses_into_typed_definition', () {
    final source =
        File('test/fixtures/html1.lexer.states.toml').readAsStringSync();
    final definition = fromStatesToml(source);

    expect(definition.name, 'html1-lexer');
    expect(definition.profile, 'lexer/v1');
    expect(definition.tokens.map((token) => token.name).toList(), [
      'Text',
      'StartTag',
      'EndTag',
      'Comment',
      'ProcessingInstruction',
      'Doctype',
      'EOF',
    ]);
    expect(
        definition.registers
            .any((register) => register.id == 'temporary_buffer'),
        isTrue);
    bool hasAction(bool Function(String) predicate) {
      return definition.transitions
          .any((transition) => transition.actions.any(predicate));
    }

    expect(hasAction((action) => action == 'create_comment'), isTrue);
    expect(hasAction((action) => action == 'create_doctype'), isTrue);
    expect(
        hasAction(
            (action) => action == 'finalize_processing_instruction_target'),
        isTrue);
    expect(definition.states.any((state) => state.id == 'rcdata'), isTrue);
    expect(
        hasAction((action) => action == 'emit_rcdata_end_tag_or_text'), isTrue);
    expect(
        hasAction((action) =>
            action.startsWith('switch_to_if_temporary_buffer_equals(')),
        isTrue);
    expect(
        hasAction((action) =>
            action.startsWith('parse_error_if_appropriate_end_tag(')),
        isTrue);
    expect(definition.fixtures, hasLength(11));
  });

  test('lexer_profile_rejects_unknown_input_classes_and_tokens', () {
    const source = r'''
format = "state-machine/v1"
profile = "lexer/v1"
name = "bad-lexer"
kind = "transducer"
initial = "data"

[[tokens]]
name = "Text"

[[states]]
id = "data"
initial = true

[[states]]
id = "done"
final = true

[[transitions]]
from = "data"
matcher = { class = "missing" }
to = "done"
actions = ["emit(EOF)"]
''';

    expect(failsParsing(source), const MarkupUnknownInputClass(id: 'missing'));
  });

  test('nfa_serializer_output_round_trips_with_epsilon_and_multiple_targets',
      () {
    final nfa = NFA(
      <String>{'q0', 'q1', 'q2'},
      <String>{'a', 'b'},
      <String, Set<String>>{
        transitionKey('q0', 'a'): <String>{'q0', 'q1'},
        transitionKey('q1', 'b'): <String>{'q2'},
        transitionKey('q2', EPSILON): <String>{'q0'},
      },
      'q0',
      <String>{'q2'},
    );

    final definition = nfa.toDefinition('contains-ab');
    final toml = definition.toStatesToml();
    final parsed = fromStatesToml(toml);
    final imported = NFA.fromDefinition(parsed);

    expect(parsed.toStatesToml(), toml);
    expect(imported.accepts(['a', 'b']), isTrue);
    expect(imported.accepts(['a', 'a', 'b']), isTrue);
  });

  test('pda_serializer_output_round_trips_with_stack_effects', () {
    final pda = PushdownAutomaton(
      <String>{'scan', 'accept'},
      <String>{'(', ')'},
      <String>{'(', r'$'},
      const <PDATransition>[
        PDATransition(
          source: 'scan',
          event: '(',
          stackRead: r'$',
          target: 'scan',
          stackPush: [r'$', '('],
        ),
        PDATransition(
          source: 'scan',
          event: ')',
          stackRead: '(',
          target: 'scan',
          stackPush: [],
        ),
        PDATransition(
          source: 'scan',
          event: null,
          stackRead: r'$',
          target: 'accept',
          stackPush: [r'$'],
        ),
      ],
      'scan',
      r'$',
      <String>{'accept'},
    );

    final definition = pda.toDefinition('balanced-parens');
    final toml = definition.toStatesToml();
    final parsed = fromStatesToml(toml);
    final imported = PushdownAutomaton.fromDefinition(parsed);

    expect(parsed.toStatesToml(), toml);
    expect(imported.accepts(['(', ')']), isTrue);
    expect(imported.accepts(['(']), isFalse);
  });

  test('deserializer_rejects_unknown_format_versions', () {
    const source = r'''
format = "state-machine/v2"
name = "turnstile"
kind = "dfa"
initial = "locked"
alphabet = ["coin"]

[[states]]
id = "locked"
initial = true
''';

    expect(failsParsing(source),
        const MarkupInvalidFormat(found: 'state-machine/v2'));
  });

  test('deserializer_rejects_duplicate_states', () {
    const source = r'''
format = "state-machine/v1"
name = "dup"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[states]]
id = "q0"

[[transitions]]
from = "q0"
on = "a"
to = "q0"
''';

    expect(failsParsing(source), const MarkupDuplicateState(id: 'q0'));
  });

  test('deserializer_rejects_unknown_transition_targets', () {
    const source = r'''
format = "state-machine/v1"
name = "bad-target"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[transitions]]
from = "q0"
on = "a"
to = "missing"
''';

    expect(failsParsing(source),
        const MarkupUnknownState(field: 'transitions.to', state: 'missing'));
  });

  test('deserializer_rejects_duplicate_dfa_transition_keys', () {
    const source = r'''
format = "state-machine/v1"
name = "nondeterministic-dfa"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[states]]
id = "q1"

[[states]]
id = "q2"

[[transitions]]
from = "q0"
on = "a"
to = "q1"

[[transitions]]
from = "q0"
on = "a"
to = "q2"
''';

    expect(failsParsing(source),
        const MarkupDuplicateDfaTransition(from: 'q0', on: 'a'));
  });

  test('deserializer_rejects_dfa_epsilon_transitions', () {
    const source = r'''
format = "state-machine/v1"
name = "epsilon-dfa"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[transitions]]
from = "q0"
on = "epsilon"
to = "q0"
''';

    expect(failsParsing(source), const MarkupDfaEpsilon(from: 'q0'));
  });

  test('deserializer_rejects_invalid_pda_stack_symbols', () {
    const source = r'''
format = "state-machine/v1"
name = "bad-stack"
kind = "pda"
initial = "scan"
alphabet = ["("]
stack_alphabet = ["$"]
initial_stack = "$"

[[states]]
id = "scan"
initial = true

[[transitions]]
from = "scan"
on = "("
to = "scan"
stack_pop = "$"
stack_push = ["missing"]
''';

    expect(failsParsing(source),
        const MarkupUnknownStackSymbol(field: 'stack_push', symbol: 'missing'));
  });

  test('deserializer_rejects_unsupported_tables_and_trailing_garbage', () {
    const unsupported = r'''
format = "state-machine/v1"
name = "guarded"
kind = "dfa"

[[modes]]
id = "never"
''';
    expect(failsParsing(unsupported), isA<MarkupUnsupportedTable>());

    final trailing = '''
format = "$stateMachineMarkupFormat" nope
name = "bad"
kind = "dfa"
''';
    expect(failsParsing(trailing), isA<MarkupParse>());
  });

  test('deserializer_rejects_malformed_strings_before_validation', () {
    const source = r'''
format = "state-machine/v1"
name = "bad
kind = "dfa"
''';

    expect(failsParsing(source), isA<MarkupParse>());
  });

  test('display_covers_all_error_variants_with_human_messages', () {
    const errors = [
      MarkupSourceTooLarge(len: 2, max: 1),
      MarkupLineTooLong(line: 1, len: 2, max: 1),
      MarkupTooManyStates(count: 2, max: 1),
      MarkupTooManyTransitions(count: 2, max: 1),
      MarkupTooManyArrayItems(line: 1, count: 2, max: 1),
      MarkupParse(line: 1, column: 2, message: 'bad'),
      MarkupMissingField(table: 'root', field: 'name'),
      MarkupDuplicateKey(table: 'root', field: 'name', line: 1),
      MarkupUnsupportedTable(table: 'actions', line: 1),
      MarkupUnsupportedField(table: 'root', field: 'metadata', line: 1),
      MarkupInvalidField(table: 'root', field: 'name', expected: 'a string'),
      MarkupInvalidFormat(found: 'state-machine/v2'),
      MarkupUnknownKind(kind: 'tm'),
      MarkupUnsupportedKind(kind: 'modal'),
      MarkupDuplicateState(id: 'q0'),
      MarkupEmptyIdentifier(field: 'states.id'),
      MarkupUnknownState(field: 'initial', state: 'missing'),
      MarkupUnknownAlphabetSymbol(symbol: 'b'),
      MarkupUnknownStackSymbol(field: 'stack_pop', symbol: 'X'),
      MarkupDuplicateArrayValue(field: 'alphabet', value: 'a'),
      MarkupMissingInitial(),
      MarkupMultipleInitialStates(states: ['q0', 'q1']),
      MarkupInitialMismatch(root: 'q0', state: 'q1'),
      MarkupEmptyTargets(from: 'q0'),
      MarkupDfaEpsilon(from: 'q0'),
      MarkupMultipleTargets(kind: 'DFA', from: 'q0', on: 'a'),
      MarkupDuplicateDfaTransition(from: 'q0', on: 'a'),
      MarkupStackEffectOnNonPda(from: 'q0'),
      MarkupMissingInitialStack(),
      MarkupMissingStackPop(from: 'q0', on: 'a'),
    ];

    for (final error in errors) {
      expect('$error', isNotEmpty);
    }
  });

  test('deserializer_rejects_parser_boundary_cases', () {
    expect(failsParsing('x' * (256 * 1024 + 1)), isA<MarkupSourceTooLarge>());
    expect(failsParsing('${'x' * (8 * 1024 + 1)}\n'), isA<MarkupLineTooLong>());
    expect(
        failsParsing(
            'format = "state-machine/v1"\nformat = "state-machine/v1"'),
        isA<MarkupDuplicateKey>());
    expect(failsParsing('metadata = "nope"'), isA<MarkupUnsupportedField>());
    expect(failsParsing('[states]\nid = "q0"'), isA<MarkupUnsupportedTable>());
    expect(failsParsing('[[states]\nid = "q0"'), isA<MarkupParse>());
    expect(failsParsing('format "state-machine/v1"'), isA<MarkupParse>());
    expect(failsParsing(' = "state-machine/v1"'), isA<MarkupParse>());
    expect(
        failsParsing('format.name = "state-machine/v1"'), isA<MarkupParse>());
    expect(
        failsParsing('format-name = "state-machine/v1"'), isA<MarkupParse>());
    expect(failsParsing('format = '), isA<MarkupParse>());
    expect(failsParsing('format = 1'), isA<MarkupParse>());
    expect(failsParsing('alphabet = [1]'), isA<MarkupParse>());
    expect(failsParsing('alphabet = ["a" "b"]'), isA<MarkupParse>());
  });

  test('deserializer_handles_comments_escapes_and_rejects_bad_escapes', () {
    const source = r'''
format = "state-machine/v1" # comment after value
name = "quote \" slash \\ newline \n unicode \u03BB"
kind = "dfa"
initial = "q0"
alphabet = ["a#not-comment", "b",] # trailing comma is allowed

[[states]]
id = "q0"
initial = true

[[transitions]]
from = "q0"
on = "a#not-comment"
to = "q0"
''';
    final definition = fromStatesToml(source);
    expect(definition.name.contains(String.fromCharCode(0x3bb)), isTrue);
    expect(definition.alphabet[0], 'a#not-comment');

    expect(failsParsing(r'format = "bad\q"'), isA<MarkupParse>());
    expect(failsParsing(r'format = "bad\u12"'), isA<MarkupParse>());
    expect(failsParsing(r'format = "bad\u12XZ"'), isA<MarkupParse>());
    expect(failsParsing(r'format = "bad\U00110000"'), isA<MarkupParse>());
  });

  test('deserializer_rejects_field_type_errors_and_missing_required_fields',
      () {
    expect(failsParsing('format = true'), isA<MarkupInvalidField>());
    expect(
        failsParsing('format = "state-machine/v1"'), isA<MarkupMissingField>());
    expect(failsParsing(r'''
format = "state-machine/v1"
name = "bad"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = "true"
'''), isA<MarkupInvalidField>());
    expect(failsParsing(r'''
format = "state-machine/v1"
name = "bad"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[transitions]]
from = "q0"
on = "a"
to = true
'''), isA<MarkupInvalidField>());
    expect(failsParsing(r'''
format = "state-machine/v1"
name = "bad"
kind = "dfa"
initial = "q0"
alphabet = ["a"]

[[states]]
id = "q0"
initial = true

[[transitions]]
from = "q0"
on = "a"
'''), isA<MarkupMissingField>());
  });

  test('validate_definition_rejects_common_model_errors', () {
    var definition = StateMachineDefinition(name: '', kind: MachineKind.dfa);
    expect(failsValidating(definition),
        const MarkupEmptyIdentifier(field: 'name'));

    definition = definition.copyWith(name: 'bad', kind: MachineKind.modal);
    expect(failsValidating(definition),
        const MarkupUnsupportedKind(kind: 'modal'));

    definition =
        definition.copyWith(kind: MachineKind.dfa, alphabet: ['a', 'a']);
    expect(failsValidating(definition),
        const MarkupDuplicateArrayValue(field: 'alphabet', value: 'a'));

    definition = definition.copyWith(alphabet: ['']);
    expect(failsValidating(definition),
        const MarkupEmptyIdentifier(field: 'alphabet'));
  });

  test('validate_definition_rejects_initial_state_mistakes', () {
    var definition = StateMachineDefinition(
      name: 'bad',
      kind: MachineKind.dfa,
      alphabet: ['a'],
      states: [const StateDefinition(id: 'q0')],
    );
    expect(failsValidating(definition), const MarkupMissingInitial());

    definition = definition.copyWith(
      initial: 'missing',
      states: [const StateDefinition(id: 'q0', initial: true)],
    );
    expect(failsValidating(definition),
        const MarkupUnknownState(field: 'initial', state: 'missing'));

    definition = definition.copyWith(
      initial: 'q0',
      states: [const StateDefinition(id: 'q0')],
    );
    expect(failsValidating(definition), const MarkupMissingInitial());

    definition = definition.copyWith(states: [
      const StateDefinition(id: 'q0', initial: true),
      const StateDefinition(id: 'q1', initial: true),
    ]);
    expect(failsValidating(definition), isA<MarkupMultipleInitialStates>());

    definition = definition.copyWith(states: [
      const StateDefinition(id: 'q1', initial: true),
    ]);
    expect(failsValidating(definition),
        const MarkupUnknownState(field: 'initial', state: 'q0'));
  });

  test('validate_definition_rejects_transition_model_errors', () {
    StateMachineDefinition base() {
      return StateMachineDefinition(
        name: 'bad',
        kind: MachineKind.dfa,
        alphabet: ['a'],
        initial: 'q0',
        states: [const StateDefinition(id: 'q0', initial: true)],
      );
    }

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: '', on: 'a', to: ['q0']),
        ])),
        const MarkupEmptyIdentifier(field: 'transitions.from'));

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 'missing', on: 'a', to: ['q0']),
        ])),
        const MarkupUnknownState(field: 'transitions.from', state: 'missing'));

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 'q0', on: 'a', to: []),
        ])),
        const MarkupEmptyTargets(from: 'q0'));

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 'q0', on: 'a', to: ['']),
        ])),
        const MarkupEmptyIdentifier(field: 'transitions.to'));

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 'q0', on: 'b', to: ['q0']),
        ])),
        const MarkupUnknownAlphabetSymbol(symbol: 'b'));

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 'q0', on: 'a', to: ['q0', 'q0']),
        ])),
        isA<MarkupMultipleTargets>());
  });

  test('validate_definition_rejects_stack_model_errors', () {
    var definition = StateMachineDefinition(
      name: 'bad',
      kind: MachineKind.nfa,
      alphabet: ['a'],
      initial: 'q0',
      states: [const StateDefinition(id: 'q0', initial: true)],
      transitions: [
        const TransitionDefinition(
            from: 'q0', on: 'a', to: ['q0'], stackPush: [r'$']),
      ],
    );
    expect(failsValidating(definition),
        const MarkupStackEffectOnNonPda(from: 'q0'));

    definition = definition.copyWith(
      kind: MachineKind.pda,
      stackAlphabet: [r'$'],
      transitions: [
        const TransitionDefinition(from: 'q0', on: 'a', to: ['q0']),
      ],
    );
    expect(failsValidating(definition), const MarkupMissingInitialStack());

    definition = definition.copyWith(initialStack: 'Z');
    expect(failsValidating(definition),
        const MarkupUnknownStackSymbol(field: 'initial_stack', symbol: 'Z'));

    definition = definition.copyWith(initialStack: r'$');
    expect(failsValidating(definition), isA<MarkupMissingStackPop>());

    definition = definition.copyWith(transitions: [
      const TransitionDefinition(
          from: 'q0', on: 'a', to: ['q0'], stackPop: 'Z'),
    ]);
    expect(failsValidating(definition),
        const MarkupUnknownStackSymbol(field: 'stack_pop', symbol: 'Z'));
  });

  test('parser_enforces_resource_limits', () {
    final states =
        StringBuffer('format = "state-machine/v1"\nname = "m"\nkind = "dfa"\n');
    for (var i = 0; i < 4097; i++) {
      states.write('[[states]]\nid = "s$i"\n');
    }
    expect(failsParsing(states.toString()),
        const MarkupTooManyStates(count: 4097, max: 4096));

    // 16385 transition headers need at least 278,545 bytes, so the
    // 256 KiB source limit always fires first; the transition-count
    // limit is unreachable (same arithmetic holds in the reference).
    final transitions =
        StringBuffer('format = "state-machine/v1"\nname = "m"\nkind = "dfa"\n');
    for (var i = 0; i < 16385; i++) {
      transitions.write('[[transitions]]\nfrom = "s"\n');
    }
    expect(failsParsing(transitions.toString()), isA<MarkupSourceTooLarge>());

    final items = List.generate(4097, (i) => '"a$i"').join(',\n');
    expect(failsParsing('alphabet = [\n$items]'),
        const MarkupTooManyArrayItems(line: 1, count: 4097, max: 4096));

    final longLine = 'x' * (8 * 1024 + 1);
    expect(
        failsParsing('alphabet = ["a",\n$longLine]'), isA<MarkupLineTooLong>());
  });

  test('parser_reads_inputs_guards_and_crlf_documents', () {
    final lines = [
      'format = "state-machine/v1"',
      'name = "m"',
      'kind = "transducer"',
      'initial = "s"',
      'alphabet = ["a"]',
      '',
      '[[inputs]]',
      'id = "vowel"',
      'matcher = { one_of = "aeiou" }',
      '',
      '[[guards]]',
      'id = "g"',
      '',
      '[[states]]',
      'id = "s"',
      'initial = true',
      '',
      '[[transitions]]',
      'from = "s"',
      'to = ["s"]',
      'matcher = { literal = "a" }',
    ];
    final definition = fromStatesToml(lines.join('\r\n'));
    expect(definition.inputs.single.id, 'vowel');
    expect(definition.inputs.single.matcher,
        const MatcherDefinition.oneOf('aeiou'));
    expect(definition.guards.single.id, 'g');
  });

  test('parser_inline_table_edges', () {
    String withMatcher(String matcher) {
      return minimalDfaSource('''
[[transitions]]
from = "q0"
matcher = $matcher
to = "q0"
''');
    }

    expect(failsParsing(withMatcher('{}')), isA<MarkupInvalidMatcher>());
    expect(failsParsing(withMatcher('{literal}')), isA<MarkupParse>());
    expect(failsParsing(withMatcher('{ = "x" }')), isA<MarkupParse>());
    expect(failsParsing(withMatcher('{a-b = "x" }')), isA<MarkupParse>());
    expect(failsParsing(withMatcher('{literal = "a", literal = "b" }')),
        isA<MarkupDuplicateKey>());
    expect(
        failsParsing(withMatcher('{literal = "a" "b" }')), isA<MarkupParse>());
    expect(failsParsing(withMatcher('{bogus = "x" }')),
        isA<MarkupInvalidMatcher>());
    expect(failsParsing(withMatcher('{eof = false }')),
        isA<MarkupInvalidMatcher>());
    expect(failsParsing(withMatcher('{anything = false }')),
        isA<MarkupInvalidMatcher>());
    // Two-entry tables exercise the comma path (then fail arity).
    expect(failsParsing(withMatcher('{literal = "a", extra = "b" }')),
        isA<MarkupInvalidMatcher>());
    // any_of_classes and lookahead tables parse into matchers.
    StateMachineDefinition parseMatcher(String matcher) {
      return fromStatesToml('''
format = "state-machine/v1"
name = "m"
kind = "transducer"
initial = "s"
alphabet = ["a"]

[[states]]
id = "s"
initial = true

[[transitions]]
from = "s"
matcher = $matcher
to = "s"
''');
    }

    expect(
        parseMatcher('{any_of_classes = ["x", "y"] }')
            .transitions
            .single
            .matcher,
        const MatcherDefinition.anyOfClasses(['x', 'y']));
    expect(
        parseMatcher('{lookahead = {literal = "a"} }')
            .transitions
            .single
            .matcher,
        const MatcherDefinition.lookahead(MatcherDefinition.literal('a')));
  });

  test('parser_string_escape_edges', () {
    String nameIs(String tomlString) {
      return 'format = "state-machine/v1"\nname = $tomlString\nkind = "dfa"\n'
          'initial = "q0"\nalphabet = ["a"]\n\n[[states]]\nid = "q0"\ninitial = true\n';
    }

    expect(fromStatesToml(nameIs(r'"a\/b"')).name, 'a/b');
    expect(
        fromStatesToml(nameIs(r'"a\bb"')).name, 'a${String.fromCharCode(8)}b');
    expect(
        fromStatesToml(nameIs(r'"a\fb"')).name, 'a${String.fromCharCode(12)}b');
    expect(fromStatesToml(nameIs(r'"\U0001F600"')).name,
        String.fromCharCode(0x1f600));
    expect(fromStatesToml(nameIs('"caf\u00e9"')).name, 'café');
    expect(fromStatesToml(nameIs('"\u20ac100"')).name.length, 4);
    expect(failsParsing('format = "a${String.fromCharCode(1)}b"'),
        isA<MarkupParse>());
  });

  test('parser_field_accessor_edges', () {
    expect(
        failsParsing(
            'format = "state-machine/v1"\nname = "m"\nkind = "dfa"\nversion = true'),
        isA<MarkupInvalidField>());
    expect(
        failsParsing(
            'format = "state-machine/v1"\nname = "m"\nkind = "dfa"\nalphabet = "a"'),
        isA<MarkupInvalidField>());
    expect(failsParsing('''
format = "state-machine/v1"
name = "m"
kind = "transducer"

[[inputs]]
id = "x"
'''), isA<MarkupMissingField>());
    expect(failsParsing('''
format = "state-machine/v1"
name = "m"
kind = "transducer"

[[inputs]]
id = "x"
matcher = "nope"
'''), isA<MarkupInvalidField>());
  });

  test('validate_profile_and_stack_declaration_edges', () {
    StateMachineDefinition transducerBase() {
      return StateMachineDefinition(
        name: 'm',
        kind: MachineKind.transducer,
        initial: 's',
        alphabet: ['a'],
        states: [const StateDefinition(id: 's', initial: true)],
        transitions: [
          const TransitionDefinition(from: 's', on: 'a', to: ['s']),
        ],
      );
    }

    expect(failsValidating(transducerBase().copyWith(profile: 'lexer/v2')),
        const MarkupUnknownProfile(profile: 'lexer/v2'));
    expect(
        failsValidating(minimalDfaDefinition().copyWith(profile: 'lexer/v1')),
        const MarkupProfileKindMismatch(profile: 'lexer/v1', kind: 'dfa'));
    expect(
        failsValidating(minimalDfaDefinition().copyWith(stackAlphabet: ['p'])),
        const MarkupUnsupportedKind(kind: 'dfa stack fields'));
    expect(
        failsValidating(minimalDfaDefinition().copyWith(transitions: [
          const TransitionDefinition(
              from: 'q0', on: 'a', to: ['q0'], stackPop: 'p'),
        ])),
        const MarkupStackEffectOnNonPda(from: 'q0'));
    expect(
        failsValidating(minimalDfaDefinition().copyWith(transitions: [
          const TransitionDefinition(
              from: 'q0', on: 'a', to: ['q0'], actions: ['fx']),
        ])),
        const MarkupUnsupportedKind(kind: 'dfa transition effects'));
    expect(
        failsValidating(minimalDfaDefinition().copyWith(transitions: [
          const TransitionDefinition(
              from: 'q0', on: 'a', to: ['q0'], consume: false),
        ])),
        const MarkupUnsupportedKind(kind: 'dfa transition effects'));
    // Transducer $any/$end events bypass the alphabet check.
    final builtins = transducerBase().copyWith(transitions: [
      const TransitionDefinition(from: 's', on: r'$any', to: ['s']),
      const TransitionDefinition(
          from: 's', on: r'$end', to: ['s'], consume: false),
    ]);
    validateDefinition(builtins);
    // Plain transducer events validate against the alphabet.
    expect(
        failsValidating(transducerBase().copyWith(transitions: [
          const TransitionDefinition(from: 's', on: 'zzz', to: ['s']),
        ])),
        const MarkupUnknownAlphabetSymbol(symbol: 'zzz'));
  });

  test('validate_transducer_transition_edges', () {
    StateMachineDefinition base() {
      return StateMachineDefinition(
        name: 'm',
        kind: MachineKind.transducer,
        initial: 's',
        alphabet: ['a'],
        states: [const StateDefinition(id: 's', initial: true)],
      );
    }

    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(
              from: 's',
              on: 'a',
              matcher: MatcherDefinition.literal('a'),
              to: ['s']),
        ])),
        const MarkupConflictingTransitionMatchers(from: 's'));
    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 's', on: null, to: ['s']),
        ])),
        const MarkupMissingTransducerMatcher(from: 's'));
    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 's', on: 'a', to: ['s', 's']),
        ])),
        const MarkupInvalidTransducerTargetCount(from: 's'));
    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(
              from: 's', on: 'a', to: ['s'], stackPop: 'p'),
        ])),
        const MarkupStackEffectOnNonPda(from: 's'));
    expect(
        failsValidating(base().copyWith(transitions: [
          const TransitionDefinition(from: 's', on: r'$end', to: ['s']),
        ])),
        const MarkupConsumingEndTransition(from: 's'));
  });

  test('validate_lexer_profile_edges', () {
    StateMachineDefinition lexerBase() {
      return StateMachineDefinition(
        name: 'm',
        kind: MachineKind.transducer,
        profile: 'lexer/v1',
        initial: 's',
        alphabet: ['a'],
        states: [const StateDefinition(id: 's', initial: true)],
        transitions: [
          const TransitionDefinition(from: 's', on: 'a', to: ['s']),
        ],
      );
    }

    expect(
        failsValidating(
            lexerBase().copyWith(tokens: [const TokenDefinition(name: '')])),
        const MarkupEmptyIdentifier(field: 'tokens.name'));
    expect(
        failsValidating(lexerBase().copyWith(tokens: [
          const TokenDefinition(name: 't'),
          const TokenDefinition(name: 't'),
        ])),
        const MarkupDuplicateToken(id: 't'));
    expect(
        failsValidating(lexerBase().copyWith(tokens: [
          const TokenDefinition(name: 't', fields: ['']),
        ])),
        const MarkupEmptyIdentifier(field: 'tokens.fields'));
    expect(
        failsValidating(lexerBase().copyWith(tokens: [
          const TokenDefinition(name: 't', fields: ['f', 'f']),
        ])),
        const MarkupDuplicateTokenField(token: 't', field: 'f'));
    expect(
        failsValidating(lexerBase().copyWith(inputs: [
          const InputDefinition(id: '', matcher: MatcherDefinition.eof()),
        ])),
        const MarkupEmptyIdentifier(field: 'inputs.id'));
    expect(
        failsValidating(lexerBase().copyWith(inputs: [
          const InputDefinition(id: 'x', matcher: MatcherDefinition.eof()),
          const InputDefinition(id: 'x', matcher: MatcherDefinition.eof()),
        ])),
        const MarkupDuplicateInput(id: 'x'));
    expect(
        failsValidating(lexerBase().copyWith(
            registers: [const RegisterDefinition(id: '', typeName: 't')])),
        const MarkupEmptyIdentifier(field: 'registers.id'));
    expect(
        failsValidating(lexerBase().copyWith(
            registers: [const RegisterDefinition(id: 'r', typeName: '')])),
        const MarkupEmptyIdentifier(field: 'registers.type'));
    expect(
        failsValidating(lexerBase().copyWith(registers: [
          const RegisterDefinition(id: 'r', typeName: 't'),
          const RegisterDefinition(id: 'r', typeName: 't'),
        ])),
        const MarkupDuplicateRegister(id: 'r'));
    expect(
        failsValidating(
            lexerBase().copyWith(guards: [const GuardDefinition(id: '')])),
        const MarkupEmptyIdentifier(field: 'guards.id'));
    expect(
        failsValidating(lexerBase().copyWith(guards: [
          const GuardDefinition(id: 'g'),
          const GuardDefinition(id: 'g'),
        ])),
        const MarkupDuplicateGuard(id: 'g'));
    expect(failsValidating(lexerBase().copyWith(done: 'missing')),
        const MarkupUnknownState(field: 'done', state: 'missing'));
    expect(failsValidating(lexerBase().copyWith(done: 's')),
        const MarkupDoneStateNotFinal(state: 's'));
    expect(
        failsValidating(lexerBase().copyWith(transitions: [
          const TransitionDefinition(
              from: 's', on: 'a', to: ['s'], guard: 'missing'),
        ])),
        const MarkupUnknownGuard(id: 'missing'));
    expect(
        failsValidating(lexerBase().copyWith(transitions: [
          const TransitionDefinition(
              from: 's', on: 'a', to: ['s'], actions: ['emit(Nope)']),
        ])),
        const MarkupUnknownToken(id: 'Nope'));
    expect(
        failsValidating(lexerBase().copyWith(transitions: [
          const TransitionDefinition(
              from: 's', on: 'a', to: ['s'], actions: ['frobnicate']),
        ])),
        const MarkupUnknownAction(action: 'frobnicate'));
    // A valid lexer action set passes, covering shared arms.
    final ok = lexerBase().copyWith(
      tokens: [const TokenDefinition(name: 'Text')],
      inputs: [
        const InputDefinition(
            id: 'vowel', matcher: MatcherDefinition.oneOf('aeiou')),
      ],
      guards: [const GuardDefinition(id: 'g')],
      transitions: [
        const TransitionDefinition(
          from: 's',
          on: null,
          to: ['s'],
          matcher: MatcherDefinition.class_('vowel'),
          guard: 'g',
          actions: [
            'flush_text',
            'emit(Text)',
            'clear_text',
            'switch_to(data)',
            'switch_to_if_temporary_buffer_equals(a, b, c)',
            'switch_to_if_appropriate_end_tag(a, b)',
            'append_text(x)',
          ],
        ),
      ],
    );
    validateDefinition(ok);
  });

  test('validate_matcher_edges', () {
    StateMachineDefinition withInputMatcher(MatcherDefinition matcher) {
      return StateMachineDefinition(
        name: 'm',
        kind: MachineKind.transducer,
        profile: 'lexer/v1',
        initial: 's',
        alphabet: ['a'],
        states: [const StateDefinition(id: 's', initial: true)],
        inputs: [InputDefinition(id: 'x', matcher: matcher)],
        transitions: [
          const TransitionDefinition(from: 's', on: 'a', to: ['s']),
        ],
      );
    }

    expect(
        failsValidating(withInputMatcher(const MatcherDefinition.literal(''))),
        isA<MarkupInvalidMatcher>());
    expect(failsValidating(withInputMatcher(const MatcherDefinition.oneOf(''))),
        isA<MarkupInvalidMatcher>());
    expect(
        failsValidating(withInputMatcher(
            const MatcherDefinition.range(start: '', end: 'z'))),
        isA<MarkupInvalidMatcher>());
    expect(
        failsValidating(
            withInputMatcher(const MatcherDefinition.anyOfClasses([]))),
        isA<MarkupInvalidMatcher>());
    expect(
        failsValidating(withInputMatcher(
            const MatcherDefinition.anyOfClasses(['missing']))),
        const MarkupUnknownInputClass(id: 'missing'));
    validateDefinition(withInputMatcher(
        const MatcherDefinition.lookahead(MatcherDefinition.eof())));
  });

  test('validate_state_and_pda_target_edges', () {
    expect(
        failsValidating(StateMachineDefinition(
          name: 'm',
          kind: MachineKind.dfa,
          alphabet: ['a'],
          initial: 's',
          states: [const StateDefinition(id: '', initial: true)],
        )),
        const MarkupEmptyIdentifier(field: 'states.id'));
    expect(
        failsValidating(StateMachineDefinition(
          name: 'm',
          kind: MachineKind.dfa,
          alphabet: ['a'],
          initial: 'q0',
          states: [
            const StateDefinition(id: 'q0'),
            const StateDefinition(id: 'q1', initial: true),
          ],
        )),
        const MarkupInitialMismatch(root: 'q0', state: 'q1'));
    expect(
        failsValidating(StateMachineDefinition(
          name: 'm',
          kind: MachineKind.pda,
          alphabet: ['a'],
          stackAlphabet: ['p'],
          initial: 's',
          initialStack: 'p',
          states: [const StateDefinition(id: 's', initial: true)],
          transitions: [
            const TransitionDefinition(
                from: 's', on: 'a', to: ['s', 's'], stackPop: 'p'),
          ],
        )),
        isA<MarkupMultipleTargets>());
  });

  test('error_value_semantics', () {
    const errors = [
      MarkupSourceTooLarge(len: 2, max: 1),
      MarkupLineTooLong(line: 1, len: 2, max: 1),
      MarkupTooManyStates(count: 2, max: 1),
      MarkupTooManyTransitions(count: 2, max: 1),
      MarkupTooManyArrayItems(line: 1, count: 2, max: 1),
      MarkupParse(line: 1, column: 2, message: 'bad'),
      MarkupMissingField(table: 't', field: 'f'),
      MarkupDuplicateKey(table: 't', field: 'f', line: 1),
      MarkupUnsupportedTable(table: 't', line: 1),
      MarkupUnsupportedField(table: 't', field: 'f', line: 1),
      MarkupInvalidField(table: 't', field: 'f', expected: 'e'),
      MarkupInvalidFormat(found: 'f'),
      MarkupUnknownKind(kind: 'k'),
      MarkupUnknownProfile(profile: 'p'),
      MarkupUnsupportedKind(kind: 'k'),
      MarkupProfileKindMismatch(profile: 'p', kind: 'k'),
      MarkupDuplicateState(id: 's'),
      MarkupDuplicateToken(id: 't'),
      MarkupDuplicateTokenField(token: 't', field: 'f'),
      MarkupDuplicateInput(id: 'i'),
      MarkupDuplicateRegister(id: 'r'),
      MarkupDuplicateGuard(id: 'g'),
      MarkupEmptyIdentifier(field: 'f'),
      MarkupUnknownState(field: 'f', state: 's'),
      MarkupUnknownAlphabetSymbol(symbol: 'a'),
      MarkupUnknownStackSymbol(field: 'f', symbol: 's'),
      MarkupUnknownInputClass(id: 'i'),
      MarkupUnknownGuard(id: 'g'),
      MarkupUnknownToken(id: 't'),
      MarkupUnknownAction(action: 'a'),
      MarkupDuplicateArrayValue(field: 'f', value: 'v'),
      MarkupMissingInitial(),
      MarkupMultipleInitialStates(states: ['a', 'b']),
      MarkupInitialMismatch(root: 'r', state: 's'),
      MarkupEmptyTargets(from: 'f'),
      MarkupDfaEpsilon(from: 'f'),
      MarkupMultipleTargets(kind: 'k', from: 'f', on: 'o'),
      MarkupDuplicateDfaTransition(from: 'f', on: 'o'),
      MarkupStackEffectOnNonPda(from: 'f'),
      MarkupMissingInitialStack(),
      MarkupMissingStackPop(from: 'f', on: 'o'),
      MarkupMissingTransducerMatcher(from: 'f'),
      MarkupConflictingTransitionMatchers(from: 'f'),
      MarkupInvalidTransducerTargetCount(from: 'f'),
      MarkupConsumingEndTransition(from: 'f'),
      MarkupInvalidMatcher(context: 'c', message: 'm'),
      MarkupDoneStateNotFinal(state: 's'),
    ];
    expect(errors, hasLength(47));
    for (final error in errors) {
      expect(error == error, isTrue);
      expect(error.hashCode, error.hashCode);
      expect('$error', isNotEmpty);
    }
    expect(
        const MarkupParse(line: 1, column: 1, message: 'a') ==
            const MarkupParse(line: 1, column: 1, message: 'b'),
        isFalse);
    expect(
        const MarkupParse(line: 1, column: 1, message: 'a') ==
            const MarkupMissingInitial(),
        isFalse);
    expect(
        const MarkupMultipleInitialStates(states: ['a']) ==
            const MarkupMultipleInitialStates(states: ['a', 'b']),
        isFalse);
    expect(
        const MarkupMultipleInitialStates(states: ['a']) ==
            const MarkupMultipleInitialStates(states: ['b']),
        isFalse);
    expect(const MarkupMissingTransducerMatcher(from: 'f').toString(),
        contains(r'$end'));
  });

  test('deserializer_rejects_unknown_and_unsupported_kinds', () {
    expect(failsParsing(r'''
format = "state-machine/v1"
name = "tm"
kind = "turing"
'''), const MarkupUnknownKind(kind: 'turing'));
    expect(
        failsParsing(
            minimalDfaSource('').replaceAll('kind = "dfa"', 'kind = "modal"')),
        const MarkupUnsupportedKind(kind: 'modal'));
  });
}
