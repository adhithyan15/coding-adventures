/// Mirror of the reference `definitions_test` integration suite.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:test/test.dart';

/// Matches a definition import failure whose message contains [part].
Matcher throwsDefinitionError(String part) {
  return throwsA(isA<StateMachineDefinitionError>()
      .having((e) => e.message, 'message', contains(part)));
}

StateDefinition state(String id, bool initial, bool accepting) {
  return StateDefinition(id: id, initial: initial, accepting: accepting);
}

StateMachineDefinition minimalDefinition(MachineKind kind) {
  return StateMachineDefinition(
    name: 'minimal',
    kind: kind,
    initial: 'start',
    alphabet: ['tick'],
    states: [state('start', true, true)],
    transitions: [
      TransitionDefinition(from: 'start', on: 'tick', to: ['start']),
    ],
  );
}

StateMachineDefinition minimalPdaDefinition() {
  final base = minimalDefinition(MachineKind.pda);
  return base.copyWith(
    stackAlphabet: [r'$'],
    initialStack: r'$',
    transitions: [
      base.transitions.single.copyWith(stackPop: r'$', stackPush: [r'$']),
    ],
  );
}

void main() {
  test('dfa_exports_turnstile_definition', () {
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
    expect(definition.name, 'turnstile');
    expect(definition.kind.asString, 'dfa');
    expect(definition.initial, 'locked');
    expect(definition.alphabet, ['coin', 'push']);
    expect(definition.states, hasLength(2));
    expect(definition.transitions, hasLength(4));
    expect(
        definition.transitions.every((transition) =>
            transition.to.length == 1 &&
            transition.stackPop == null &&
            transition.stackPush.isEmpty),
        isTrue);
  });

  test('nfa_exports_multiple_targets_and_epsilon_transitions', () {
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
    final branching = definition.transitions.firstWhere(
        (transition) => transition.from == 'q0' && transition.on == 'a');
    final epsilon = definition.transitions
        .firstWhere((transition) => transition.from == 'q2');

    expect(definition.kind.asString, 'nfa');
    expect(branching.to, ['q0', 'q1']);
    expect(epsilon.on, isNull);
    expect(epsilon.to, ['q0']);
  });

  test('pda_exports_stack_alphabet_and_stack_effects', () {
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
    final push =
        definition.transitions.firstWhere((transition) => transition.on == '(');
    final epsilon = definition.transitions
        .firstWhere((transition) => transition.on == null);

    expect(definition.kind.asString, 'pda');
    expect(definition.stackAlphabet, [r'$', '(']);
    expect(definition.initialStack, r'$');
    expect(push.stackPop, r'$');
    expect(push.stackPush, [r'$', '(']);
    expect(epsilon.to, ['accept']);
  });

  test('dfa_import_preserves_exported_language', () {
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

    final imported = DFA.fromDefinition(dfa.toDefinition('turnstile'));

    expect(imported.accepts(['coin']), isTrue);
    expect(imported.accepts(['push', 'coin']), isTrue);
    expect(imported.accepts(['coin', 'push']), isFalse);
  });

  test('nfa_import_preserves_epsilon_and_branching_behavior', () {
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

    final imported = NFA.fromDefinition(nfa.toDefinition('contains-ab'));

    expect(imported.accepts(['a', 'b']), isTrue);
    expect(imported.accepts(['a', 'a', 'b']), isTrue);
    expect(imported.accepts(['a', 'b', 'a', 'b']), isTrue);
    expect(imported.accepts(['b', 'a']), isFalse);
  });

  test('pda_import_preserves_stack_behavior', () {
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
          event: '(',
          stackRead: '(',
          target: 'scan',
          stackPush: ['(', '('],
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

    final imported =
        PushdownAutomaton.fromDefinition(pda.toDefinition('balanced-parens'));

    expect(imported.accepts([]), isTrue);
    expect(imported.accepts(['(', ')']), isTrue);
    expect(imported.accepts(['(', '(', ')', ')']), isTrue);
    expect(imported.accepts(['(']), isFalse);
    expect(imported.accepts([')']), isFalse);
  });

  test('dfa_import_rejects_wrong_kind_epsilon_and_stack_effects', () {
    final wrongKind = minimalDefinition(MachineKind.nfa);
    expect(() => DFA.fromDefinition(wrongKind),
        throwsDefinitionError('expected dfa'));

    final epsilon = minimalDefinition(MachineKind.dfa).copyWith(
      transitions: [
        minimalDefinition(MachineKind.dfa).transitions.single.copyWith(on: null)
      ],
    );
    expect(() => DFA.fromDefinition(epsilon), throwsDefinitionError('epsilon'));

    final stacked = minimalDefinition(MachineKind.dfa).copyWith(
      transitions: [
        minimalDefinition(MachineKind.dfa)
            .transitions
            .single
            .copyWith(stackPop: r'$')
      ],
    );
    expect(() => DFA.fromDefinition(stacked), throwsDefinitionError('stack'));
  });

  test('dfa_import_rejects_multi_target_transitions', () {
    final base = minimalDefinition(MachineKind.dfa);
    final definition = base.copyWith(
      transitions: [
        base.transitions.single.copyWith(to: ['start', 'start']),
      ],
    );

    expect(() => DFA.fromDefinition(definition),
        throwsDefinitionError('exactly one target'));
  });

  test('nfa_import_rejects_stack_effects_and_empty_targets', () {
    final base = minimalDefinition(MachineKind.nfa);
    final stacked = base.copyWith(
      transitions: [
        base.transitions.single.copyWith(stackPush: [r'$']),
      ],
    );
    expect(() => NFA.fromDefinition(stacked), throwsDefinitionError('stack'));

    final empty = base.copyWith(
      transitions: [base.transitions.single.copyWith(to: [])],
    );
    expect(() => NFA.fromDefinition(empty),
        throwsDefinitionError('at least one target'));
  });

  test('nfa_import_rejects_empty_string_event_as_epsilon', () {
    final base = minimalDefinition(MachineKind.nfa);
    final definition = base.copyWith(
      transitions: [base.transitions.single.copyWith(on: '')],
    );

    expect(() => NFA.fromDefinition(definition),
        throwsDefinitionError('None for epsilon'));
  });

  test('pda_import_rejects_missing_stack_fields_and_unknown_symbols', () {
    final base = minimalDefinition(MachineKind.pda).copyWith(
      stackAlphabet: [r'$'],
      initialStack: r'$',
    );
    expect(() => PushdownAutomaton.fromDefinition(base),
        throwsDefinitionError('stack_pop'));

    final unknown = base.copyWith(
      transitions: [
        base.transitions.single.copyWith(stackPop: '!'),
      ],
    );
    expect(() => PushdownAutomaton.fromDefinition(unknown),
        throwsDefinitionError('stack alphabet'));
  });

  test('pda_import_rejects_unknown_transition_states', () {
    final base = minimalPdaDefinition();
    final badSource = base.copyWith(
      transitions: [base.transitions.single.copyWith(from: 'missing')],
    );
    expect(() => PushdownAutomaton.fromDefinition(badSource),
        throwsDefinitionError('source'));

    final base2 = minimalPdaDefinition();
    final badTarget = base2.copyWith(
      transitions: [
        base2.transitions.single.copyWith(to: ['missing'])
      ],
    );
    expect(() => PushdownAutomaton.fromDefinition(badTarget),
        throwsDefinitionError('target'));
  });

  test('future_machine_kinds_have_stable_definition_names', () {
    expect(MachineKind.modal.asString, 'modal');
    expect(MachineKind.statechart.asString, 'statechart');
    expect(MachineKind.transducer.asString, 'transducer');
  });

  test('import_rejects_bad_initial_markers', () {
    final missing = minimalDefinition(MachineKind.dfa).copyWith(initial: null);
    expect(() => DFA.fromDefinition(missing),
        throwsDefinitionError('initial state'));

    final base = minimalDefinition(MachineKind.dfa);
    final unflagged = base.copyWith(
      states: [base.states.single.copyWith(initial: false)],
    );
    expect(() => DFA.fromDefinition(unflagged),
        throwsDefinitionError('exactly one initial'));

    final base2 = minimalDefinition(MachineKind.dfa);
    final twoFlagged = base2.copyWith(
      states: [...base2.states, state('other', true, false)],
    );
    expect(() => DFA.fromDefinition(twoFlagged),
        throwsDefinitionError('exactly one initial'));

    final base3 = minimalDefinition(MachineKind.dfa);
    final mismatched = base3.copyWith(
      states: [
        base3.states.single.copyWith(initial: false),
        state('other', true, false),
      ],
    );
    expect(() => DFA.fromDefinition(mismatched),
        throwsDefinitionError('mismatch'));
  });

  test('import_rejects_duplicate_states_and_alphabet_entries', () {
    final base = minimalDefinition(MachineKind.dfa);
    final dupState = base.copyWith(
      states: [...base.states, state('start', false, false)],
    );
    expect(() => DFA.fromDefinition(dupState),
        throwsDefinitionError('Duplicate state'));

    final base2 = minimalDefinition(MachineKind.dfa);
    final dupAlpha = base2.copyWith(alphabet: ['tick', 'tick']);
    expect(() => DFA.fromDefinition(dupAlpha),
        throwsDefinitionError('Duplicate alphabet'));
  });

  test('dfa_import_rejects_stack_declarations_and_duplicate_transitions', () {
    final base = minimalDefinition(MachineKind.dfa);
    final stacked = base.copyWith(stackAlphabet: [r'$']);
    expect(() => DFA.fromDefinition(stacked),
        throwsDefinitionError('stack alphabet'));

    final base2 = minimalDefinition(MachineKind.dfa);
    final duped = base2.copyWith(
      transitions: [...base2.transitions, base2.transitions.single],
    );
    expect(() => DFA.fromDefinition(duped),
        throwsDefinitionError('duplicate transition'));
  });

  test('nfa_import_rejects_stack_declarations', () {
    final definition =
        minimalDefinition(MachineKind.nfa).copyWith(initialStack: r'$');
    expect(() => NFA.fromDefinition(definition),
        throwsDefinitionError('initial stack'));
  });

  test('definition_value_semantics', () {
    expect(MachineKind.dfa.asString, 'dfa');
    expect(MachineKind.nfa.asString, 'nfa');
    expect(MachineKind.pda.asString, 'pda');
    expect(const TokenDefinition(name: 't'),
        const TokenDefinition(name: 't', fields: []));
    expect(const TokenDefinition(name: 't').hashCode,
        const TokenDefinition(name: 't').hashCode);
    expect(const TokenDefinition(name: 'a') == const TokenDefinition(name: 'b'),
        isFalse);
    expect('${const TokenDefinition(name: 't')}', contains('t'));
    expect(
        const InputDefinition(id: 'i', matcher: MatcherDefinition.literal('x')),
        const InputDefinition(
            id: 'i', matcher: MatcherDefinition.literal('x')));
    expect(
        const InputDefinition(
                id: 'i', matcher: MatcherDefinition.literal('x')) ==
            const InputDefinition(id: 'i', matcher: MatcherDefinition.eof()),
        isFalse);
    expect(const RegisterDefinition(id: 'r', typeName: 'int').toString(),
        contains('int'));
    expect(const GuardDefinition(id: 'g') == const GuardDefinition(id: 'h'),
        isFalse);
    expect(const FixtureDefinition(name: 'f', input: 'i', tokens: ['t']).tokens,
        ['t']);
    expect(
        const FixtureDefinition(name: 'f', input: 'i') ==
            const FixtureDefinition(name: 'f', input: 'j'),
        isFalse);
    // Every matcher variant: equality, hash, debug rendering.
    const matchers = [
      MatcherDefinition.literal('x'),
      MatcherDefinition.eof(),
      MatcherDefinition.anything(),
      MatcherDefinition.class_('c'),
      MatcherDefinition.oneOf('ab'),
      MatcherDefinition.range(start: '0', end: '9'),
      MatcherDefinition.anyOfClasses(['a', 'b']),
      MatcherDefinition.lookahead(MatcherDefinition.literal('x')),
    ];
    for (final m in matchers) {
      expect(m == m, isTrue);
      expect(m.hashCode, m.hashCode);
      expect(m.debugString, isNotEmpty);
      expect('$m', m.debugString);
    }
    expect(const MatcherDefinition.literal('x').debugString, 'Literal("x")');
    expect(const MatcherDefinition.eof().debugString, 'Eof');
    expect(const MatcherDefinition.range(start: '0', end: '9').debugString,
        'Range { start: "0", end: "9" }');
    expect(const MatcherDefinition.anyOfClasses(['a']).debugString,
        'AnyOfClasses(["a"])');
    expect(
        const MatcherDefinition.lookahead(MatcherDefinition.eof()).debugString,
        'Lookahead(Eof)');
    expect(
        const MatcherDefinition.literal('x') == const MatcherDefinition.eof(),
        isFalse);
    expect(
        const MatcherDefinition.class_('a') ==
            const MatcherDefinition.class_('b'),
        isFalse);
    expect(
        const MatcherDefinition.oneOf('a') ==
            const MatcherDefinition.oneOf('b'),
        isFalse);
    expect(
        const MatcherDefinition.range(start: '0', end: '9') ==
            const MatcherDefinition.range(start: '0', end: '8'),
        isFalse);
    expect(
        const MatcherDefinition.anyOfClasses(['a']) ==
            const MatcherDefinition.anyOfClasses(['b']),
        isFalse);
    expect(
        const MatcherDefinition.lookahead(MatcherDefinition.eof()) ==
            const MatcherDefinition.lookahead(MatcherDefinition.anything()),
        isFalse);
    // State/transition copyWith, including set-to-null.
    const s = StateDefinition(id: 's', initial: true, accepting: true);
    expect(s.copyWith().id, 's');
    expect(s.copyWith(finalState: true).finalState, isTrue);
    expect(s.copyWith(externalEntry: true).externalEntry, isTrue);
    expect('$s', contains('s'));
    expect(s == const StateDefinition(id: 's', initial: true, accepting: false),
        isFalse);
    const t = TransitionDefinition(from: 'a', on: 'e', to: ['b']);
    expect(t.copyWith(on: null).on, isNull);
    expect(t.copyWith(on: 'f').on, 'f');
    expect(t.copyWith(matcher: const MatcherDefinition.eof()).matcher,
        const MatcherDefinition.eof());
    expect(t.copyWith(guard: 'g').guard, 'g');
    expect(t.copyWith(guard: null).guard, isNull);
    expect(t.copyWith(stackPop: 'p').stackPop, 'p');
    expect(t.copyWith(stackPush: ['p']).stackPush, ['p']);
    expect(t.copyWith(actions: ['a']).actions, ['a']);
    expect(t.copyWith(consume: false).consume, isFalse);
    expect(t.copyWith(from: 'x').from, 'x');
    expect('$t', contains('a'));
    expect(
        t ==
            const TransitionDefinition(
                from: 'a', on: 'e', to: ['b'], consume: false),
        isFalse);
    // Whole-definition copyWith incl. nullable resets.
    final d = minimalDefinition(MachineKind.dfa);
    expect(d.copyWith().name, 'minimal');
    expect(d.copyWith(name: 'n').name, 'n');
    expect(d.copyWith(version: 'v').version, 'v');
    expect(d.copyWith(version: null).version, isNull);
    expect(d.copyWith(profile: 'p').profile, 'p');
    expect(d.copyWith(runtimeMin: 'r').runtimeMin, 'r');
    expect(d.copyWith(done: 'd').done, 'd');
    expect(d.copyWith(done: null).done, isNull);
    expect(d.copyWith(tokens: [const TokenDefinition(name: 't')]).tokens,
        hasLength(1));
    expect(d.copyWith(inputs: []).inputs, isEmpty);
    expect(d.copyWith(registers: []).registers, isEmpty);
    expect(d.copyWith(guards: []).guards, isEmpty);
    expect(d.copyWith(fixtures: []).fixtures, isEmpty);
    expect(d.copyWith(includes: ['i']).includes, ['i']);
    expect('$d', contains('minimal'));
    expect(d == d.copyWith(), isTrue);
    expect(d.hashCode, d.copyWith().hashCode);
    expect(d == minimalDefinition(MachineKind.nfa), isFalse);
    expect(const StateMachineDefinitionError('m').toString(), contains('m'));
    expect(
        const StateMachineDefinitionError('m') ==
            const StateMachineDefinitionError('n'),
        isFalse);
  });

  test('definition_hash_escape_and_compare_arms', () {
    expect(const StateMachineDefinitionError('m').hashCode,
        const StateMachineDefinitionError('m').hashCode);
    const inputDef =
        InputDefinition(id: 'i', matcher: MatcherDefinition.literal('x'));
    expect(inputDef.hashCode, inputDef.hashCode);
    expect('$inputDef', contains('i'));
    const regDef = RegisterDefinition(id: 'r', typeName: 'int');
    expect(regDef == regDef, isTrue);
    expect(regDef.hashCode, regDef.hashCode);
    expect(
        regDef == const RegisterDefinition(id: 'r', typeName: 'str'), isFalse);
    const guardDef = GuardDefinition(id: 'g');
    expect(guardDef.hashCode, guardDef.hashCode);
    expect('$guardDef', contains('g'));
    const fixDef = FixtureDefinition(name: 'f', input: 'i', tokens: ['t']);
    expect(fixDef.hashCode, fixDef.hashCode);
    expect('$fixDef', contains('f'));
    expect(
        fixDef == const FixtureDefinition(name: 'f', input: 'i', tokens: ['u']),
        isFalse);
    expect(
        fixDef == const FixtureDefinition(name: 'f', input: 'i', tokens: ['t']),
        isTrue);
    const st = StateDefinition(id: 's');
    expect(st == st.copyWith(finalState: true), isFalse);
    expect(st == st.copyWith(externalEntry: true), isFalse);
    expect(st.hashCode, st.copyWith().hashCode);
    // Every escape arm, incl. control characters.
    expect(const MatcherDefinition.literal('"a"').debugString,
        'Literal("\\"a\\"")');
    expect(const MatcherDefinition.literal(r'a\b').debugString,
        r'Literal("a\\b")');
    expect(const MatcherDefinition.literal('a\nb').debugString,
        r'Literal("a\nb")');
    expect(const MatcherDefinition.literal('a\rb').debugString,
        r'Literal("a\rb")');
    expect(const MatcherDefinition.literal('a\tb').debugString,
        r'Literal("a\tb")');
    expect(const MatcherDefinition.literal('a\x00b').debugString,
        r'Literal("a\0b")');
    expect(const MatcherDefinition.literal('\x01').debugString,
        'Literal("\\u{1}")');
    expect(const MatcherDefinition.literal('\x7f').debugString,
        'Literal("\\u{7f}")');
  });

  test('import_rejects_malformed_definitions', () {
    expect(() => NFA.fromDefinition(minimalDefinition(MachineKind.dfa)),
        throwsDefinitionError('expected nfa'));
    expect(
        () => PushdownAutomaton.fromDefinition(
            minimalDefinition(MachineKind.dfa)),
        throwsDefinitionError('expected pda'));
    // Empty state id.
    final base = minimalDefinition(MachineKind.dfa);
    final emptyId = base.copyWith(states: [state('', true, true)]);
    expect(() => DFA.fromDefinition(emptyId),
        throwsDefinitionError('must not be empty'));
    // Initial missing from states.
    final missingInitial =
        minimalDefinition(MachineKind.dfa).copyWith(initial: 'nope');
    expect(() => DFA.fromDefinition(missingInitial),
        throwsDefinitionError('not in the definition states'));
    // Empty alphabet entry.
    final base2 = minimalDefinition(MachineKind.dfa);
    final emptyAlpha = base2.copyWith(alphabet: ['']);
    expect(() => DFA.fromDefinition(emptyAlpha),
        throwsDefinitionError('must not be empty'));
    // Unknown transition event.
    final base3 = minimalDefinition(MachineKind.dfa);
    final badEvent = base3.copyWith(
      transitions: [base3.transitions.single.copyWith(on: 'nope')],
    );
    expect(() => DFA.fromDefinition(badEvent),
        throwsDefinitionError('not in the alphabet'));
    // NFA merges repeated (from, on) entries.
    final nbase = minimalDefinition(MachineKind.nfa).copyWith(
      states: [state('start', true, true), state('other', false, false)],
    );
    final merged = nbase.copyWith(transitions: [
      const TransitionDefinition(from: 'start', on: 'tick', to: ['start']),
      const TransitionDefinition(from: 'start', on: 'tick', to: ['other']),
    ]);
    final nfa = NFA.fromDefinition(merged);
    expect(nfa.accepts(['tick']), isTrue);
    // PDA rejects duplicate index keys in the definition channel.
    final pbase = minimalPdaDefinition();
    final duped = pbase.copyWith(
      transitions: [...pbase.transitions, pbase.transitions.single],
    );
    expect(() => PushdownAutomaton.fromDefinition(duped),
        throwsDefinitionError('must be deterministic'));
  });

  test('pda_import_rejects_unknown_events_and_stack_push_symbols', () {
    final base = minimalPdaDefinition();
    final badEvent = base.copyWith(
      transitions: [base.transitions.single.copyWith(on: 'missing')],
    );
    expect(() => PushdownAutomaton.fromDefinition(badEvent),
        throwsDefinitionError('alphabet'));

    final base2 = minimalPdaDefinition();
    final badPush = base2.copyWith(
      transitions: [
        base2.transitions.single.copyWith(stackPush: ['!'])
      ],
    );
    expect(() => PushdownAutomaton.fromDefinition(badPush),
        throwsDefinitionError('stack alphabet'));
  });
}
