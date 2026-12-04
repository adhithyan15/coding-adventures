/// Property tests: parsing is deterministic and serializer output
/// round-trips, with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:coding_adventures_state_machine_markup_deserializer/state_machine_markup_deserializer.dart';
import 'package:coding_adventures_state_machine_markup_serializer/state_machine_markup_serializer.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<String> _ident() {
  const pieces = ['q', 's', 'a', 'b', '0', '1', '_'];
  return Gen.list(1, 5, Gen.oneOf([for (final p in pieces) Gen.constant(p)]))
      .map((parts) => parts.join());
}

Gen<StateMachineDefinition> _dfaDefinition() {
  return Gen.tuple3(
    Gen.list(1, 3, _ident()),
    Gen.list(1, 2, _ident()),
    Gen.u8(),
  ).map((t) {
    final states = t.$1.toSet().toList();
    final alphabet = t.$2.toSet().toList();
    return StateMachineDefinition(
      name: 'prop',
      kind: MachineKind.dfa,
      initial: states.first,
      alphabet: alphabet,
      states: [
        for (var i = 0; i < states.length; i++)
          StateDefinition(id: states[i], initial: i == 0),
      ],
      transitions: [
        for (final s in states)
          for (final e in alphabet)
            if ((s.hashCode + e.hashCode + t.$3) % 2 == 0)
              TransitionDefinition(from: s, on: e, to: [states.first]),
      ],
    );
  });
}

String _outcomeOf(String Function() run) {
  try {
    return 'ok:${run()}';
  } on StateMachineMarkupError catch (e) {
    return 'err:$e';
  }
}

void main() {
  group('properties', () {
    test('parsing is deterministic', () {
      check(
        'deterministic',
        checkProperty<String>(
          BigInt.from(53111),
          PbtOptions(numTests: 300, seed: BigInt.from(53111)),
          (rng) => Gen.list(
              0,
              6,
              Gen.oneOf([
                Gen.constant('format = "state-machine/v1"'),
                Gen.constant('name = "m"'),
                Gen.constant('kind = "dfa"'),
                Gen.constant('[[states]]'),
                Gen.constant('id = "q0"'),
                Gen.constant('[[transitions]]'),
                Gen.constant('from = "q0"'),
                Gen.constant('on = "a"'),
                Gen.constant('to = "q0"'),
                Gen.constant('# comment'),
                Gen.constant(''),
                Gen.constant('{{{'),
                _ident(),
              ])).sample(rng).join('\n'),
          (source) {
            final first = _outcomeOf(() => fromStatesToml(source).name);
            final second = _outcomeOf(() => fromStatesToml(source).name);
            return first == second;
          },
        ),
      );
    });

    test('serializer output round-trips identically', () {
      check(
        'serialize-parse-serialize',
        checkProperty<StateMachineDefinition>(
          BigInt.from(53112),
          PbtOptions(numTests: 150, seed: BigInt.from(53112)),
          (rng) => _dfaDefinition().sample(rng),
          (definition) {
            final once = definition.toStatesToml();
            final parsed = fromStatesToml(once);
            final twice = parsed.toStatesToml();
            return once == twice;
          },
        ),
      );
    });
  });
}
