/// Property tests: definition export/import round-trips preserve
/// machine behavior, with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _states = ['s0', 's1', 's2'];
const _events = ['a', 'b'];
const _stack = [r'$', 'x'];

Gen<T> _pick<T>(List<T> options) {
  return Gen.u8().map((i) => options[i % options.length]);
}

void main() {
  group('properties', () {
    test('dfa round-trip preserves acceptance', () {
      check(
        'dfa-round-trip',
        checkProperty<({DFA dfa, List<String> events})>(
          BigInt.from(51111),
          PbtOptions(numTests: 200, seed: BigInt.from(51111)),
          (rng) {
            final states = <String>{_pick(_states).sample(rng)};
            for (var i = 0; i < 2; i++) {
              if (Gen.boolean().sample(rng)) {
                states.add(_pick(_states).sample(rng));
              }
            }
            final initial = states.first;
            final transitions = <String, String>{};
            for (final s in states) {
              for (final e in _events) {
                if (Gen.boolean().sample(rng)) {
                  transitions[transitionKey(s, e)] =
                      _pick(states.toList()).sample(rng);
                }
              }
            }
            final accepting = states
                .where((_) => Gen.boolean().sample(rng))
                .toSet();
            final dfa = DFA(
                states, _events.toSet(), transitions, initial, accepting);
            return (
              dfa: dfa,
              events: Gen.list(0, 8, _pick(_events)).sample(rng)
            );
          },
          (input) {
            final imported =
                DFA.fromDefinition(input.dfa.toDefinition('prop'));
            return imported.accepts(input.events) ==
                input.dfa.accepts(input.events);
          },
        ),
      );
    });

    test('nfa round-trip preserves acceptance', () {
      check(
        'nfa-round-trip',
        checkProperty<({NFA nfa, List<String> events})>(
          BigInt.from(51112),
          PbtOptions(numTests: 150, seed: BigInt.from(51112)),
          (rng) {
            final states = <String>{_pick(_states).sample(rng)};
            for (var i = 0; i < 2; i++) {
              if (Gen.boolean().sample(rng)) {
                states.add(_pick(_states).sample(rng));
              }
            }
            final initial = states.first;
            final transitions = <String, Set<String>>{};
            for (final s in states) {
              for (final e in [..._events, EPSILON]) {
                if (Gen.boolean().sample(rng)) {
                  transitions[transitionKey(s, e)] = {
                    _pick(states.toList()).sample(rng)
                  };
                }
              }
            }
            final accepting = states
                .where((_) => Gen.boolean().sample(rng))
                .toSet();
            final nfa = NFA(
                states, _events.toSet(), transitions, initial, accepting);
            return (
              nfa: nfa,
              events: Gen.list(0, 8, _pick(_events)).sample(rng)
            );
          },
          (input) {
            final imported =
                NFA.fromDefinition(input.nfa.toDefinition('prop'));
            return imported.accepts(input.events) ==
                input.nfa.accepts(input.events);
          },
        ),
      );
    });

    test('pda round-trip preserves acceptance', () {
      check(
        'pda-round-trip',
        checkProperty<({PushdownAutomaton pda, List<String> events})>(
          BigInt.from(51113),
          PbtOptions(numTests: 100, seed: BigInt.from(51113)),
          (rng) {
            final states = <String>{_pick(_states).sample(rng)};
            if (Gen.boolean().sample(rng)) {
              states.add(_pick(_states).sample(rng));
            }
            final initial = states.first;
            final transitions = <PDATransition>[];
            final seen = <String>{};
            for (final s in states) {
              for (final e in [..._events, '']) {
                for (final r in _stack) {
                  if (!Gen.boolean().sample(rng)) continue;
                  final key = '$s|$e|$r';
                  if (!seen.add(key)) continue;
                  transitions.add(PDATransition(
                    source: s,
                    event: e.isEmpty ? null : e,
                    stackRead: r,
                    target: _pick(states.toList()).sample(rng),
                    stackPush: Gen.boolean().sample(rng)
                        ? [_pick(_stack).sample(rng)]
                        : [],
                  ));
                }
              }
            }
            final accepting = states
                .where((_) => Gen.boolean().sample(rng))
                .toSet();
            final pda = PushdownAutomaton(states, _events.toSet(),
                _stack.toSet(), transitions, initial, r'$', accepting);
            return (
              pda: pda,
              events: Gen.list(0, 6, _pick(_events)).sample(rng)
            );
          },
          (input) {
            final imported = PushdownAutomaton.fromDefinition(
                input.pda.toDefinition('prop'));
            return imported.accepts(input.events) ==
                input.pda.accepts(input.events);
          },
        ),
      );
    });

    test('transducer round-trip preserves steps', () {
      check(
        'transducer-round-trip',
        checkProperty<({EffectfulStateMachine m, List<String> events})>(
          BigInt.from(51114),
          PbtOptions(numTests: 150, seed: BigInt.from(51114)),
          (rng) {
            final states = <String>{_pick(_states).sample(rng)};
            if (Gen.boolean().sample(rng)) {
              states.add(_pick(_states).sample(rng));
            }
            final transitions = <EffectfulTransition>[];
            for (final s in states) {
              final roll = Gen.u8().sample(rng) % 3;
              final matcher = roll == 0
                  ? EffectfulMatcher.event(_pick(_events).sample(rng))
                  : (roll == 1
                      ? const EffectfulMatcher.any()
                      : const EffectfulMatcher.end());
              transitions.add(EffectfulTransition(
                source: s,
                matcher: matcher,
                target: _pick(states.toList()).sample(rng),
                effects: ['fx'],
                consume: matcher is! EffectfulEndMatcher,
              ));
            }
            final machine = EffectfulStateMachine(states, _events.toSet(),
                transitions, states.first, <String>{});
            return (
              m: machine,
              events: Gen.list(0, 6, _pick(_events)).sample(rng)
            );
          },
          (input) {
            String run(EffectfulStateMachine m) {
              final out = <String>[];
              for (final e in input.events) {
                try {
                  final step = m.process(EffectfulInput.event(e));
                  out.add('${step.to}:${step.effects.join(',')}');
                } on StateMachineDefinitionError catch (err) {
                  out.add('ERR:${err.message}');
                  break;
                }
              }
              return out.join(';');
            }

            final imported = EffectfulStateMachine.fromDefinition(
                input.m.toDefinition('prop'));
            return run(imported) == run(input.m);
          },
        ),
      );
    });
  });
}
