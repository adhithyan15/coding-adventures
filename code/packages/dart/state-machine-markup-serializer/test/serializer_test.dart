/// Mirror of the reference `toml_test` integration suite.
library;

import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:coding_adventures_state_machine_markup_serializer/state_machine_markup_serializer.dart';
import 'package:test/test.dart';

void main() {
  test('dfa_definition_serializes_to_state_machine_markup', () {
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

    expect(
      dfa.toDefinition('turnstile').toStatesToml(),
      '''format = "state-machine/v1"
name = "turnstile"
kind = "dfa"
initial = "locked"
alphabet = ["coin", "push"]

[[states]]
id = "locked"
initial = true

[[states]]
id = "unlocked"
accepting = true

[[transitions]]
from = "locked"
on = "coin"
to = "unlocked"

[[transitions]]
from = "locked"
on = "push"
to = "locked"

[[transitions]]
from = "unlocked"
on = "coin"
to = "unlocked"

[[transitions]]
from = "unlocked"
on = "push"
to = "locked"
''',
    );
  });

  test('nfa_definition_serializes_multiple_targets_and_epsilon', () {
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

    expect(
      nfa.toDefinition('contains-ab').toStatesToml(),
      '''format = "state-machine/v1"
name = "contains-ab"
kind = "nfa"
initial = "q0"
alphabet = ["a", "b"]

[[states]]
id = "q0"
initial = true

[[states]]
id = "q1"

[[states]]
id = "q2"
accepting = true

[[transitions]]
from = "q0"
on = "a"
to = ["q0", "q1"]

[[transitions]]
from = "q1"
on = "b"
to = "q2"

[[transitions]]
from = "q2"
on = "epsilon"
to = "q0"
''',
    );
  });

  test('pda_definition_serializes_stack_effects', () {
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

    expect(
      pda.toDefinition('balanced-parens').toStatesToml(),
      r'''format = "state-machine/v1"
name = "balanced-parens"
kind = "pda"
initial = "scan"
alphabet = ["(", ")"]
stack_alphabet = ["$", "("]
initial_stack = "$"

[[states]]
id = "accept"
accepting = true

[[states]]
id = "scan"
initial = true

[[transitions]]
from = "scan"
on = "epsilon"
to = "accept"
stack_pop = "$"
stack_push = ["$"]

[[transitions]]
from = "scan"
on = "("
to = "scan"
stack_pop = "$"
stack_push = ["$", "("]

[[transitions]]
from = "scan"
on = ")"
to = "scan"
stack_pop = "("
stack_push = []
''',
    );
  });

  test('serializer_escapes_toml_strings', () {
    final dfa = DFA(
      <String>{'needs"quote', 'line\nbreak'},
      <String>{r'slash\event'},
      <String, String>{
        transitionKey('needs"quote', r'slash\event'): 'line\nbreak',
      },
      'needs"quote',
      <String>{'line\nbreak'},
    );

    final toml = dfa.toDefinition('escape-test').toStatesToml();
    expect(toml, contains(r'id = "needs\"quote"'));
    expect(toml, contains(r'id = "line\nbreak"'));
    expect(toml, contains(r'on = "slash\\event"'));
  });

  test('serializer_omits_absent_headers_and_extra_layers', () {
    const definition = StateMachineDefinition(
      name: 'bare',
      kind: MachineKind.dfa,
      version: '9',
      profile: 'p',
      runtimeMin: 'r',
      done: 'd',
      includes: ['i'],
      tokens: [TokenDefinition(name: 't')],
    );
    final toml = definition.toStatesToml();
    // Only the automaton shape is serialized; metadata layers are not.
    expect(toml, contains('format = "state-machine/v1"'));
    expect(toml, isNot(contains('version')));
    expect(toml, isNot(contains('profile')));
    expect(toml, isNot(contains('runtime')));
    expect(toml, isNot(contains('done')));
    expect(toml, isNot(contains('includes')));
    expect(toml, isNot(contains('tokens')));
    expect(toml, isNot(contains('initial =')));
    expect(toml, isNot(contains('alphabet')));
    expect(toml, isNot(contains('[[states]]')));
    expect(toml, isNot(contains('[[transitions]]')));
    expect(toml.endsWith('\n'), isTrue);
    // The top-level function agrees with the extension method.
    expect(toStatesToml(definition), toml);
    expect(stateMachineMarkupFormat, 'state-machine/v1');
  });

  test('serializer_orders_transitions_by_full_key', () {
    StateMachineDefinition defWith(List<TransitionDefinition> transitions) {
      return StateMachineDefinition(
        name: 'm',
        kind: MachineKind.transducer,
        initial: 's',
        alphabet: ['a', 'b'],
        states: [
          const StateDefinition(id: 's', initial: true),
          const StateDefinition(id: 't'),
        ],
        transitions: transitions,
      );
    }

    List<String> fromsOf(StateMachineDefinition d) {
      return d
          .toStatesToml()
          .split('\n')
          .where((l) => l.startsWith('from = '))
          .toList();
    }

    List<String> onsOf(StateMachineDefinition d) {
      return d
          .toStatesToml()
          .split('\n')
          .where((l) => l.startsWith('on = '))
          .toList();
    }

    // from, then on (null sorts as empty, first).
    final byFrom = defWith([
      const TransitionDefinition(from: 't', on: 'b', to: ['s']),
      const TransitionDefinition(from: 's', on: null, to: ['s']),
      const TransitionDefinition(from: 's', on: 'a', to: ['s']),
    ]);
    expect(onsOf(byFrom), ['on = "epsilon"', 'on = "a"', 'on = "b"']);
    // to-list lexicographic order breaks from/on ties.
    final byTo = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['t']),
      const TransitionDefinition(from: 's', on: 'a', to: ['s']),
    ]);
    expect(
        byTo.toStatesToml().split('[[transitions]]')[1], contains('to = "s"'));
    // stackPop None sorts before Some.
    final byPop = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], stackPop: 'p'),
      const TransitionDefinition(from: 's', on: 'a', to: ['s']),
    ]);
    expect(byPop.toStatesToml().split('[[transitions]]')[1],
        isNot(contains('stack_pop')));
    // Both orders compare (sort direction is input-dependent).
    final byPopFlipped = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['s']),
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], stackPop: 'p'),
    ]);
    expect(byPopFlipped.toStatesToml().split('[[transitions]]')[1],
        isNot(contains('stack_pop')));
    // Two present pops compare by value.
    final byPopValue = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], stackPop: 'q'),
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], stackPop: 'p'),
    ]);
    expect(byPopValue.toStatesToml().split('[[transitions]]')[1],
        contains('stack_pop = "p"'));
    // stackPush lexicographic order breaks ties.
    final byPush = defWith([
      const TransitionDefinition(
          from: 's', on: 'a', to: ['s'], stackPush: ['b']),
      const TransitionDefinition(
          from: 's', on: 'a', to: ['s'], stackPush: ['a']),
    ]);
    expect(byPush.toStatesToml().split('[[transitions]]')[1],
        contains('stack_push = ["a"]'));
    // actions lexicographic order breaks ties.
    final byActions = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], actions: ['z']),
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], actions: ['a']),
    ]);
    expect(byActions.toStatesToml().split('[[transitions]]')[1],
        contains('actions = ["a"]'));
    // consume=false sorts before consume=true.
    final byConsume = defWith([
      const TransitionDefinition(from: 's', on: 'a', to: ['s']),
      const TransitionDefinition(from: 's', on: 'a', to: ['s'], consume: false),
    ]);
    expect(byConsume.toStatesToml().split('[[transitions]]')[1],
        contains('consume = false'));
    expect(fromsOf(byFrom).length, 3);
  });

  test('serializer_emits_flags_actions_and_empty_arrays', () {
    const definition = StateMachineDefinition(
      name: 'm',
      kind: MachineKind.transducer,
      initial: 's',
      states: [
        StateDefinition(id: 's', initial: true, externalEntry: true),
        StateDefinition(id: 't', finalState: true),
      ],
      transitions: [
        TransitionDefinition(
          from: 's',
          on: null,
          to: [],
          actions: ['fx'],
          consume: false,
        ),
      ],
    );
    final toml = definition.toStatesToml();
    expect(toml, contains('external_entry = true'));
    expect(toml, contains('final = true'));
    expect(toml, contains('to = []'));
    expect(toml, contains('actions = ["fx"]'));
    expect(toml, contains('consume = false'));
  });

  test('serializer_escapes_control_characters', () {
    String render(String value) {
      final definition = StateMachineDefinition(
        name: 'm',
        kind: MachineKind.dfa,
        states: [StateDefinition(id: value)],
        transitions: [],
      );
      return definition.toStatesToml();
    }

    expect(render(String.fromCharCode(0x08)), contains(r'\b'));
    expect(render(String.fromCharCode(0x0c)), contains(r'\f'));
    expect(render(String.fromCharCode(0x0d)), contains(r'\r'));
    expect(render(String.fromCharCode(0x09)), contains(r'\t'));
    expect(render(String.fromCharCode(0x01)), contains(r'\u{0001}'));
    expect(render(String.fromCharCode(0x7f)), contains(r'\u{007F}'));
    expect(render(String.fromCharCode(0x85)), contains(r'\u{0085}'));
    // Astral scalars and lone surrogates pass through unescaped.
    expect(render(String.fromCharCode(0x1f600)),
        contains(String.fromCharCode(0x1f600)));
    expect(render(String.fromCharCode(0xd800)),
        contains(String.fromCharCode(0xd800)));
  });
}
