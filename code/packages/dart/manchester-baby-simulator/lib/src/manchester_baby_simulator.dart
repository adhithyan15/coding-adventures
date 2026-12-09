library;

// SPDX-License-Identifier: Apache-2.0
//
// BabyFunctional simulator for the Manchester Baby (SSEM), the machine that ran
// the first stored program on 21 June 1948.
//
// The complete architectural state is just a 32-word Williams-tube store, a
// 32-bit accumulator, and a five-bit control-instruction counter. The counter
// is unusual: hardware increments it *before* fetching an instruction. It is
// therefore reset to 31 so the first fetch comes from line 0.
//
// Dart integers are 64-bit, so every 32-bit architectural operation masks
// explicitly to reproduce the reference wrapping exactly.

import 'dart:typed_data';

/// Number of 32-bit lines in the Williams-tube store.
const int storeWords = 32;

const int _ciMask = 0x1f;
const int _initialCi = _ciMask;
const int _u32Mask = 0xffffffff;

/// The three-bit function field in bits 13 through 15 of an instruction.
enum BabyFunction {
  /// Unconditional jump to the line named by the store word.
  jump,

  /// Jump relative by the store word's two's-complement value.
  jumpRelative,

  /// Load the negated store word into the accumulator.
  loadNegative,

  /// Store the accumulator into the addressed line.
  store,

  /// Subtract the store word from the accumulator.
  subtract,

  /// Alternate subtract encoding, equivalent to [subtract].
  alternateSubtract,

  /// Skip the next instruction for a negative accumulator.
  compare,

  /// Halt the machine.
  stop;

  /// The reference `{:?}` spelling.
  String get debugName => const [
        'Jump',
        'JumpRelative',
        'LoadNegative',
        'Store',
        'Subtract',
        'AlternateSubtract',
        'Compare',
        'Stop',
      ][index];
}

const List<BabyFunction> _functionByCode = [
  BabyFunction.jump,
  BabyFunction.jumpRelative,
  BabyFunction.loadNegative,
  BabyFunction.store,
  BabyFunction.subtract,
  BabyFunction.alternateSubtract,
  BabyFunction.compare,
  BabyFunction.stop,
];

/// Encode the architecturally meaningful fields of a Baby instruction.
///
/// The operand is masked to the five-bit store-address range. Compare and stop
/// ignore the operand in hardware, but retaining it here accurately reflects
/// the instruction word's layout.
int encodeInstruction(BabyFunction function, int operand) =>
    (function.index << 13) | (operand & 0x1f);

/// An owned snapshot of the Baby's complete architectural state.
final class BabyState {
  BabyState._({
    required this.store,
    required this.accumulator,
    required this.ci,
    required this.halted,
  });

  /// Construct a state directly, as the reference's public fields allow.
  ///
  /// The store must hold exactly [storeWords] unsigned 32-bit
  /// words, the accumulator must be an unsigned 32-bit value,
  /// and the counter must be an unsigned 8-bit value; anything
  /// else throws [ArgumentError], since the reference fixed
  /// arrays cannot express it.
  factory BabyState({
    required List<int> store,
    required int accumulator,
    required int ci,
    required bool halted,
  }) {
    if (store.length != storeWords) {
      throw ArgumentError.value(
        store.length,
        'store.length',
        'must hold exactly $storeWords words',
      );
    }
    for (final word in store) {
      if (word < 0 || word > _u32Mask) {
        throw ArgumentError.value(
          word,
          'store word',
          'must be an unsigned 32-bit value',
        );
      }
    }
    if (accumulator < 0 || accumulator > _u32Mask) {
      throw ArgumentError.value(
        accumulator,
        'accumulator',
        'must be an unsigned 32-bit value',
      );
    }
    if (ci < 0 || ci > 0xff) {
      throw ArgumentError.value(
        ci,
        'ci',
        'must be an unsigned 8-bit value',
      );
    }
    return BabyState._(
      store: List<int>.unmodifiable(store),
      accumulator: accumulator,
      ci: ci,
      halted: halted,
    );
  }

  /// The 32 Williams-tube store lines (unmodifiable snapshot).
  final List<int> store;

  /// The 32-bit accumulator as an unsigned value.
  final int accumulator;

  /// The control-instruction counter.
  final int ci;

  /// Whether the machine has halted.
  final bool halted;

  /// Interpret the accumulator as a signed two's-complement value.
  int get accumulatorSigned =>
      accumulator >= 0x80000000 ? accumulator - 0x100000000 : accumulator;

  /// Return the word at the current control-instruction line.
  int get presentInstruction => store[ci & _ciMask];

  @override
  bool operator ==(Object other) =>
      other is BabyState &&
      other.accumulator == accumulator &&
      other.ci == ci &&
      other.halted == halted &&
      _wordsEqual(other.store, store);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(store),
        accumulator,
        ci,
        halted,
      );

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'BabyState { store: [${store.join(', ')}], accumulator: $accumulator, ci: $ci, halted: $halted }';
}

/// One fetch-decode-execute cycle, suitable for a debugger or teaching UI.
final class StepTrace {
  const StepTrace._({
    required this.pcBefore,
    required this.pcAfter,
    required this.instruction,
    required this.mnemonic,
    required this.description,
  });

  /// CI before the machine's mandatory pre-increment.
  final int pcBefore;

  /// CI after the instruction's effects.
  final int pcAfter;

  /// The fetched instruction word.
  final int instruction;

  /// The instruction mnemonic.
  final String mnemonic;

  /// The mnemonic with its fetched line.
  final String description;

  // The mnemonic and description are pure functions of the
  // fetched instruction and program counter, so comparing the
  // triple is exactly trace equality; the redundant conjuncts
  // would add uncoverable branches.
  @override
  bool operator ==(Object other) =>
      other is StepTrace &&
      other.pcBefore == pcBefore &&
      other.pcAfter == pcAfter &&
      other.instruction == instruction;

  @override
  int get hashCode => Object.hash(
        pcBefore,
        pcAfter,
        instruction,
      );

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'StepTrace { pc_before: $pcBefore, pc_after: $pcAfter, '
      'instruction: $instruction, mnemonic: "$mnemonic", '
      'description: "$description" }';
}

/// Result of a clean, bounded run that reached STP.
final class ExecutionResult {
  const ExecutionResult._({
    required this.halted,
    required this.steps,
    required this.finalState,
    required this.traces,
  });

  /// Always true: only halting runs return a result.
  final bool halted;

  /// The number of executed steps.
  final int steps;

  /// The owned final machine state.
  final BabyState finalState;

  /// One trace per executed step, in order.
  final List<StepTrace> traces;

  // `halted` is always true on results, so it carries no
  // distinguishing power; the remaining fields are ordered so
  // each conjunct is independently falsifiable.
  @override
  bool operator ==(Object other) =>
      other is ExecutionResult &&
      other.steps == steps &&
      _tracesEqual(other.traces, traces) &&
      other.finalState == finalState;

  @override
  int get hashCode => Object.hash(
        steps,
        Object.hashAll(traces),
        finalState,
      );

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'ExecutionResult { halted: $halted, steps: $steps, '
      'final_state: $finalState, traces: [${traces.join(', ')}] }';
}

/// Fail-closed errors for lifecycle operations.
sealed class BabyError implements Exception {
  const BabyError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// A step was requested after the machine halted.
final class Halted extends BabyError {
  const Halted();

  @override
  bool operator ==(Object other) => other is Halted;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'Halted';

  @override
  String toString() => 'the Manchester Baby is halted';
}

/// A load origin fell outside the store.
final class InvalidOrigin extends BabyError {
  const InvalidOrigin(this.origin);

  /// The rejected origin, in store lines.
  final int origin;

  @override
  bool operator ==(Object other) =>
      other is InvalidOrigin && other.origin == origin;

  @override
  int get hashCode => origin.hashCode;

  @override
  String get debugName => 'InvalidOrigin { origin: $origin }';

  @override
  String toString() =>
      'store origin $origin is outside the 0..$storeWords range';
}

/// A run exhausted its step bound before reaching STP.
final class MaxStepsExceeded extends BabyError {
  const MaxStepsExceeded(this.maxSteps);

  /// The rejected step bound.
  final int maxSteps;

  @override
  bool operator ==(Object other) =>
      other is MaxStepsExceeded && other.maxSteps == maxSteps;

  @override
  int get hashCode => maxSteps.hashCode;

  @override
  String get debugName => 'MaxStepsExceeded { max_steps: $maxSteps }';

  @override
  String toString() => 'maximum execution step count $maxSteps exceeded';
}

/// Instruction-level Manchester Baby simulator.
final class BabySimulator {
  /// Construct a machine in its documented power-on state.
  BabySimulator()
      : _store = List<int>.filled(storeWords, 0),
        _accumulator = 0,
        _ci = _initialCi,
        _halted = false;

  final List<int> _store;
  int _accumulator;
  int _ci;
  bool _halted;

  /// Clear the store and restore all registers to their power-on values.
  void reset() {
    _store.fillRange(0, _store.length, 0);
    _accumulator = 0;
    _ci = _initialCi;
    _halted = false;
  }

  /// Load complete little-endian words at a word-addressed origin.
  ///
  /// An incomplete trailing word is ignored, and input beyond
  /// line 31 is not written. The returned count is the number
  /// of words actually loaded. A negative origin is
  /// unrepresentable as the reference `usize` and joins the
  /// [InvalidOrigin] channel.
  int load(Uint8List program, int origin) {
    if (origin < 0 || origin >= storeWords) {
      throw InvalidOrigin(origin);
    }

    var loaded = 0;
    final completeWords = program.length ~/ 4;
    final capacity = storeWords - origin;
    final count = completeWords < capacity ? completeWords : capacity;
    for (var offset = 0; offset < count; offset++) {
      final base = offset * 4;
      _store[origin + offset] = program[base] |
          (program[base + 1] << 8) |
          (program[base + 2] << 16) |
          (program[base + 3] << 24);
      loaded += 1;
    }
    return loaded;
  }

  /// Execute one pre-increment, fetch, decode, and execute cycle.
  StepTrace step() {
    if (_halted) {
      throw const Halted();
    }

    final ciBefore = _ci;
    _ci = (_ci + 1) & _ciMask;
    final fetchedLine = _ci;
    final instruction = _store[fetchedLine];
    final operand = instruction & 0x1f;
    final function = _functionByCode[(instruction >> 13) & 0x7];

    final mnemonic = _executeInstruction(function, operand);
    return StepTrace._(
      pcBefore: ciBefore,
      pcAfter: _ci,
      instruction: instruction,
      mnemonic: mnemonic,
      description: '$mnemonic @ line $fetchedLine',
    );
  }

  /// Run an already-loaded machine until STP, subject to a mandatory bound.
  ///
  /// A negative bound is unrepresentable as the reference
  /// `usize` and throws [ArgumentError] instead of looping
  /// without a bound.
  ExecutionResult run(int maxSteps) {
    if (maxSteps < 0) {
      throw ArgumentError.value(
        maxSteps,
        'maxSteps',
        'must be non-negative',
      );
    }
    final traces = <StepTrace>[];

    while (!_halted) {
      if (traces.length == maxSteps) {
        throw MaxStepsExceeded(maxSteps);
      }
      traces.add(step());
    }

    return ExecutionResult._(
      halted: true,
      steps: traces.length,
      finalState: getState(),
      traces: List<StepTrace>.unmodifiable(traces),
    );
  }

  /// Reset, load at line 0, and execute a program until STP or the step bound.
  ExecutionResult execute(Uint8List program, int maxSteps) {
    reset();
    load(program, 0);
    return run(maxSteps);
  }

  /// Return an owned snapshot that cannot alias later machine mutations.
  BabyState getState() => BabyState._(
        store: List<int>.unmodifiable(List<int>.from(_store)),
        accumulator: _accumulator,
        ci: _ci,
        halted: _halted,
      );

  String _executeInstruction(BabyFunction function, int operand) {
    switch (function) {
      case BabyFunction.jump:
        _ci = (_store[operand] & 0xff) & _ciMask;
        return 'JMP $operand';
      case BabyFunction.jumpRelative:
        _ci = (((_ci + _store[operand]) & _u32Mask) & 0xff) & _ciMask;
        return 'JRP $operand';
      case BabyFunction.loadNegative:
        _accumulator = (-_store[operand]) & _u32Mask;
        return 'LDN $operand';
      case BabyFunction.store:
        _store[operand] = _accumulator;
        return 'STO $operand';
      case BabyFunction.subtract:
      case BabyFunction.alternateSubtract:
        _accumulator = (_accumulator - _store[operand]) & _u32Mask;
        return 'SUB $operand';
      case BabyFunction.compare:
        if (_accumulator & 0x80000000 != 0) {
          _ci = (_ci + 1) & _ciMask;
        }
        return 'CMP';
      case BabyFunction.stop:
        _halted = true;
        return 'STP';
    }
  }

  // A simulator is exactly its snapshot; delegating keeps
  // one equality definition for both.
  @override
  bool operator ==(Object other) =>
      other is BabySimulator && getState() == other.getState();

  @override
  int get hashCode => getState().hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'BabySimulator { store: [${_store.join(', ')}], accumulator: $_accumulator, ci: $_ci, halted: $_halted }';
}

// Both helpers compare only same-length lists: every store
// holds exactly [storeWords] words and every result carries
// exactly [ExecutionResult.steps] traces (both fixed at
// construction behind private constructors), so length checks
// would add uncoverable branches.
bool _wordsEqual(List<int> left, List<int> right) {
  for (var i = 0; i < left.length; i++) {
    if (left[i] != right[i]) {
      return false;
    }
  }
  return true;
}

bool _tracesEqual(List<StepTrace> left, List<StepTrace> right) {
  for (var i = 0; i < left.length; i++) {
    if (left[i] != right[i]) {
      return false;
    }
  }
  return true;
}
