/// Hostile-input fuzz campaign for the virtual-machine lane over the
/// in-lane `fuzz` package: raw bytes decode into random opcode streams
/// over a total handler set. Only [VMError] (and [StateError] for frozen
/// misuse, never triggered here) may escape; every run must be
/// deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

void registerTotal(GenericVM vm) {
  String? pushConst(GenericVM vm, Instruction i, CodeObject c) {
    final op = i.operand;
    final idx = op is IndexOperand ? op.index : 0;
    if (idx < 0 || idx >= c.constants.length) {
      throw const InvalidOperandError('bad const');
    }
    vm.push(c.constants[idx]);
    return null;
  }

  String? add(GenericVM vm, Instruction i, CodeObject c) {
    final b = vm.pop();
    final a = vm.pop();
    if (a is IntValue && b is IntValue) {
      // Wrapping add (fail-closed on overflow like the VM's own ints).
      vm.push(IntValue((a.value + b.value).toSigned(64)));
      return null;
    }
    throw const VMTypeError('need ints');
  }

  String? jump(GenericVM vm, Instruction i, CodeObject c) {
    final op = i.operand;
    if (op is! IndexOperand) {
      throw const InvalidOperandError('need index');
    }
    // Clamp to stay total (never throws RangeError from the run loop).
    vm.jumpTo(op.index.clamp(0, c.instructions.length));
    return null;
  }

  vm.registerOpcode(Opcodes.loadConst, pushConst);
  vm.registerOpcode(Opcodes.add, add);
  vm.registerOpcode(Opcodes.jump, jump);
  vm.registerOpcode(Opcodes.halt, (vm, i, c) {
    vm.halted = true;
    return null;
  });
}

CodeObject programFromBytes(Uint8List input) {
  final consts = <Value>[
    const IntValue(1),
    const IntValue(2),
    const IntValue(3),
  ];
  final instructions = <Instruction>[];
  for (var k = 0; k + 1 < input.length && k < 60; k += 2) {
    final op = input[k] % 4;
    final arg = input[k + 1] % 4;
    switch (op) {
      case 0:
        instructions.add(
            Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(arg)));
      case 1:
        instructions.add(const Instruction(opcode: Opcodes.add));
      case 2:
        instructions.add(
            Instruction(opcode: Opcodes.jump, operand: IndexOperand(arg * 3)));
      case 3:
        instructions.add(const Instruction(opcode: Opcodes.halt));
    }
  }
  return CodeObject(instructions: instructions, constants: consts, names: []);
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);

  List<VMTrace>? run() {
    final vm = GenericVM();
    registerTotal(vm);
    try {
      // Bound steps: hostile jumps could otherwise loop (same bound a
      // real embedder applies; the core loop itself is unbounded).
      final traces = <VMTrace>[];
      final code = programFromBytes(input);
      var steps = 0;
      while (!vm.halted && vm.pc < code.instructions.length) {
        if (steps++ > 10000) return null;
        traces.add(vm.step(code));
      }
      cov.recordEdge(traces.length % 64);
      return traces;
    } on VMError {
      return null;
    }
  }

  List<VMTrace>? first;
  try {
    first = run();
  } on StateError {
    first = null;
  }
  List<VMTrace>? second;
  try {
    second = run();
  } on StateError {
    second = null;
  }
  if ((first == null) != (second == null)) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  if (first != null && second != null) {
    if (first.length != second.length) {
      return const OutcomeCrash('model-divergence', ['trace-unstable']);
    }
    for (var i = 0; i < first.length; i++) {
      if (first[i].pc != second[i].pc ||
          first[i].description != second[i].description) {
        return const OutcomeCrash('model-divergence', ['trace-unstable']);
      }
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile programs fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 0, 0, 1, 1, 0, 3, 0]),
      Uint8List.fromList([0, 5, 1, 1, 2, 9, 3, 0]),
      Uint8List.fromList([2, 2, 2, 2, 2, 2]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(555), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
