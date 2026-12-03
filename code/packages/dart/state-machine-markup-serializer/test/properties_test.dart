/// Property tests: serialization is deterministic and ordered, with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_state_machine/state_machine.dart';
import 'package:coding_adventures_state_machine_markup_serializer/state_machine_markup_serializer.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<String> _name() {
  const pieces = ['s', 't', 'a', 'b', 'x', '0', '-', '_'];
  return Gen.list(1, 6, Gen.oneOf([for (final p in pieces) Gen.constant(p)]))
      .map((parts) => parts.join());
}

Gen<StateMachineDefinition> _definition() {
  return Gen.tuple3(
    Gen.list(0, 4, _name()),
    Gen.list(0, 5, _name()),
    Gen.boolean(),
  ).map((t) {
    final states = t.$1.toSet().toList();
    return StateMachineDefinition(
      name: 'prop',
      kind: MachineKind.nfa,
      initial: states.isEmpty ? null : states.first,
      alphabet: ['a', 'b'],
      states: [
        for (var i = 0; i < states.length; i++)
          StateDefinition(id: states[i], initial: i == 0),
      ],
      transitions: [
        for (final from in t.$2)
          TransitionDefinition(
            from: from,
            on: t.$3 ? 'a' : null,
            to: states.isEmpty ? [] : [states.first],
          ),
      ],
    );
  });
}

void main() {
  group('properties', () {
    test('serialization is deterministic', () {
      check(
        'deterministic',
        checkProperty<StateMachineDefinition>(
          BigInt.from(52111),
          PbtOptions(numTests: 200, seed: BigInt.from(52111)),
          (rng) => _definition().sample(rng),
          (definition) {
            return definition.toStatesToml() == definition.toStatesToml();
          },
        ),
      );
    });

    test('states and transitions emit in sorted order', () {
      check(
        'sorted-output',
        checkProperty<StateMachineDefinition>(
          BigInt.from(52112),
          PbtOptions(numTests: 200, seed: BigInt.from(52112)),
          (rng) => _definition().sample(rng),
          (definition) {
            final toml = definition.toStatesToml();
            if (!toml.endsWith('\n')) return false;
            if (!toml.startsWith('format = "state-machine/v1"\n')) {
              return false;
            }
            final ids = [
              for (final line in toml.split('\n'))
                if (line.startsWith('id = ')) line.substring(6, line.length - 1)
            ];
            for (var i = 1; i < ids.length; i++) {
              if (compareStrings(ids[i - 1], ids[i]) > 0) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
