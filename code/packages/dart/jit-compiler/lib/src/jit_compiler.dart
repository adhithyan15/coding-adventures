library;

// SPDX-License-Identifier: Apache-2.0
//
// Threshold-based JIT profiler and block registry shell.
//
// A real JIT compiler decides which bytecode regions are worth
// compiling and manages the native blocks that replace
// interpretation. This package implements only those first
// management layers: hot-path execution profiling,
// threshold-based hot detection, shell native-block
// registration, and deoptimization hooks. It does not lower
// bytecode to machine code.
//
// Fidelity notes: counts, thresholds, and offsets are [BigInt]
// (the reference uses `u64`/`usize`). Thresholds validate to
// `1..2^64 - 1` and offsets to `0..2^64 - 1` with
// [ArgumentError] outside (the reference type system plus its
// `hot_threshold > 0` assertion make anything else
// unconstructible). Execution counts wrap modulo 2^64 exactly
// like the reference release build; the wrap itself needs 2^64
// increments so no test reaches it, but the masking arithmetic
// is identical for every value. Returned blocks are deep
// snapshots (the reference lends shared borrows, which forbid
// caller-side mutation); installed assumption lists are copied
// (the reference moves the vector). Map iteration follows
// sorted-key order on both sides (`BTreeMap` vs `SplayTreeMap`).

import 'dart:collection';

/// 2^64 - 1, the `u64`/`usize` maximum.
final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;

/// Target architecture the future JIT would emit native code for.
enum TargetIsa {
  riscV,
  arm,
  x86;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() {
    switch (this) {
      case TargetIsa.riscV:
        return 'RiscV';
      case TargetIsa.arm:
        return 'Arm';
      case TargetIsa.x86:
        return 'X86';
    }
  }
}

/// Configuration for a JIT compiler instance.
final class JitCompilerConfig {
  /// Create a new configuration.
  ///
  /// Throws [ArgumentError] when [hotThreshold] is outside
  /// `1..2^64 - 1` (the reference asserts `> 0` on a `u64`).
  factory JitCompilerConfig({
    required TargetIsa target,
    required BigInt hotThreshold,
  }) {
    if (hotThreshold <= BigInt.zero || hotThreshold > _mask64) {
      throw ArgumentError.value(
        hotThreshold,
        'hotThreshold',
        'must be in 1..2^64 - 1',
      );
    }
    return JitCompilerConfig._(target: target, hotThreshold: hotThreshold);
  }

  const JitCompilerConfig._({required this.target, required this.hotThreshold});

  /// The target architecture.
  final TargetIsa target;

  /// The execution count at which a path turns hot.
  final BigInt hotThreshold;

  @override
  bool operator ==(Object other) =>
      other is JitCompilerConfig &&
      other.target == target &&
      other.hotThreshold == hotThreshold;

  @override
  int get hashCode => Object.hash(target, hotThreshold);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'JitCompilerConfig { hot_threshold: $hotThreshold, target: $target }';
}

/// Snapshot of profiling information for one bytecode offset.
final class HotPathProfile {
  const HotPathProfile({
    required this.bytecodeOffset,
    required this.executionCount,
    required this.isHot,
  });

  /// The bytecode offset.
  final BigInt bytecodeOffset;

  /// The execution count.
  final BigInt executionCount;

  /// Whether the count reached the threshold.
  final bool isHot;

  @override
  bool operator ==(Object other) =>
      other is HotPathProfile &&
      other.bytecodeOffset == bytecodeOffset &&
      other.executionCount == executionCount &&
      other.isHot == isHot;

  @override
  int get hashCode => Object.hash(bytecodeOffset, executionCount, isHot);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'HotPathProfile { bytecode_offset: $bytecodeOffset, '
      'execution_count: $executionCount, is_hot: $isHot }';
}

/// Shell representation of a compiled native block.
///
/// The [machineCode] buffer remains empty in the current
/// implementation. It exists so the rest of the API already
/// reflects the shape of a future JIT.
final class NativeBlock {
  NativeBlock({
    required this.bytecodeOffset,
    required this.target,
    List<int>? machineCode,
    List<String>? assumptions,
  })  : machineCode = List.of(machineCode ?? <int>[]),
        assumptions = List.of(assumptions ?? <String>[]);

  /// The bytecode offset.
  final BigInt bytecodeOffset;

  /// The target architecture.
  final TargetIsa target;

  /// The machine code buffer (empty for shell blocks).
  final List<int> machineCode;

  /// The assumptions guarding the block.
  final List<String> assumptions;

  /// A deep snapshot.
  NativeBlock snapshot() => NativeBlock(
        bytecodeOffset: bytecodeOffset,
        target: target,
        machineCode: List.of(machineCode),
        assumptions: List.of(assumptions),
      );

  bool _listsEqual<T>(List<T> a, List<T> b) {
    if (a.length != b.length) {
      return false;
    }
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) {
        return false;
      }
    }
    return true;
  }

  @override
  bool operator ==(Object other) =>
      other is NativeBlock &&
      other.bytecodeOffset == bytecodeOffset &&
      other.target == target &&
      _listsEqual(other.machineCode, machineCode) &&
      _listsEqual(other.assumptions, assumptions);

  @override
  int get hashCode => Object.hash(
        bytecodeOffset,
        target,
        Object.hashAll(machineCode),
        Object.hashAll(assumptions),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'NativeBlock { bytecode_offset: $bytecodeOffset, target: $target, '
      'machine_code: [${machineCode.join(', ')}], '
      'assumptions: [${assumptions.map(_q).join(', ')}] }';
}

/// Threshold-based JIT profiler and block registry.
final class JitCompiler {
  /// Create a new shell JIT compiler.
  JitCompiler(JitCompilerConfig config) : _config = config;

  final JitCompilerConfig _config;
  final SplayTreeMap<BigInt, BigInt> _executionCounts =
      SplayTreeMap<BigInt, BigInt>();
  final SplayTreeMap<BigInt, NativeBlock> _nativeBlocks =
      SplayTreeMap<BigInt, NativeBlock>();

  /// The configuration (immutable, safe to share).
  JitCompilerConfig get config => _config;

  void _checkOffset(BigInt bytecodeOffset) {
    if (bytecodeOffset < BigInt.zero || bytecodeOffset > _mask64) {
      throw ArgumentError.value(
        bytecodeOffset,
        'bytecodeOffset',
        'must be in 0..2^64 - 1',
      );
    }
  }

  /// Record one execution of the bytecode instruction at [bytecodeOffset].
  ///
  /// Returns `true` exactly when the path transitions to hot on this call.
  bool observeExecution(BigInt bytecodeOffset) {
    _checkOffset(bytecodeOffset);
    // Wrapping add, exactly like the reference release build:
    // the mask is the identity for every reachable count and
    // wraps at 2^64 just as `u64` does.
    final count =
        ((_executionCounts[bytecodeOffset] ?? BigInt.zero) + BigInt.one) &
            _mask64;
    _executionCounts[bytecodeOffset] = count;
    return count == _config.hotThreshold;
  }

  /// Return the profiling snapshot for one bytecode offset, if it
  /// has ever executed.
  HotPathProfile? profile(BigInt bytecodeOffset) {
    _checkOffset(bytecodeOffset);
    final executionCount = _executionCounts[bytecodeOffset];
    if (executionCount == null) {
      return null;
    }
    return HotPathProfile(
      bytecodeOffset: bytecodeOffset,
      executionCount: executionCount,
      isHot: executionCount >= _config.hotThreshold,
    );
  }

  /// Install a shell native block for a bytecode offset.
  ///
  /// This mimics the moment where a future code generator would
  /// hand a compiled block back to the VM. For now, the machine
  /// code buffer is intentionally empty. Returns a snapshot of
  /// the installed block.
  NativeBlock installShellBlock(
    BigInt bytecodeOffset,
    List<String> assumptions,
  ) {
    _checkOffset(bytecodeOffset);
    final block = NativeBlock(
      bytecodeOffset: bytecodeOffset,
      target: _config.target,
      machineCode: const [],
      assumptions: List.of(assumptions),
    );
    _nativeBlocks[bytecodeOffset] = block;
    return block.snapshot();
  }

  /// Check whether a native block is registered for this bytecode offset.
  bool hasNativeBlock(BigInt bytecodeOffset) {
    _checkOffset(bytecodeOffset);
    return _nativeBlocks.containsKey(bytecodeOffset);
  }

  /// Borrow the registered native block for this bytecode offset.
  ///
  /// Returns a snapshot; mutating it cannot affect the registry.
  NativeBlock? nativeBlock(BigInt bytecodeOffset) {
    _checkOffset(bytecodeOffset);
    return _nativeBlocks[bytecodeOffset]?.snapshot();
  }

  /// Remove a native block and fall back to interpreted execution.
  NativeBlock? deoptimize(BigInt bytecodeOffset) {
    _checkOffset(bytecodeOffset);
    return _nativeBlocks.remove(bytecodeOffset);
  }

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() {
    final counts =
        _executionCounts.entries.map((e) => '${e.key}: ${e.value}').join(', ');
    final blocks =
        _nativeBlocks.entries.map((e) => '${e.key}: ${e.value}').join(', ');
    return 'JitCompiler { config: ${_config.toString()}, '
        'execution_counts: {$counts}, native_blocks: {$blocks} }';
  }
}

/// Quote [s] like Rust's `{:?}` Debug format for strings.
String _q(String s) => '"${_debugEscape(s)}"';

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Short forms (`\"`, `\\`, `\n`, `\r`, `\t`, `\0`), then
/// `\u{hex}` for every other non-printable scalar: C0, DEL, C1,
/// spaces other than U+0020, line/paragraph separators, format
/// controls, private use, and noncharacters. Adapted from the
/// probe-verified lane-46 table.
///
/// Known boundary (shared with lane 46): unassigned (Cn)
/// scalars print raw here while Rust escapes them — matching
/// that needs Rust's exact Unicode tables. Differentials keep
/// display strings away from Cn scalars.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Non-printable scalars above U+009F, as inclusive ranges: Zs
/// sans space, Zl, Zp, Cf, Co, and FDD0–FDEF (noncharacters
/// U+nFFFE/F are handled by the trailing rule).
bool _isUnprintable(int r) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (r >= range.$1 && r <= range.$2) {
      return true;
    }
  }
  return (r & 0xFFFF) >= 0xFFFE;
}
