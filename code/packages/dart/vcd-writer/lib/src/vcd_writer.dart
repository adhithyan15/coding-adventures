library;

// SPDX-License-Identifier: Apache-2.0
//
// Streaming text writer for the VCD format defined in IEEE 1364-2005 §18.
// VCD files are read by GTKWave, Surfer, ModelSim, and every other waveform
// viewer.
//
// The writer is intentionally decoupled from any specific simulator: callers
// feed it time-stamped value changes via [VcdWriter.valueChange]. An [attach]
// helper integrates it with hardware-vm-style event callbacks.
//
// Fidelity notes: simulation time is a Dart integer capped at 2^63 - 1 (the
// reference counts in `u64`; larger values fail closed); vector widths above
// 2^32 - 1 fail closed likewise. Shift masking for absurd widths follows the
// reference release build exactly (verified by probe). `dumpInitial` emits in
// declaration order; the reference iterates an unordered map, so multi-signal
// dump order is intentionally unspecified on both sides.

/// One variable declared in the VCD header.
final class VarDef {
  const VarDef({
    required this.name,
    required this.width,
    required this.varId,
    required this.kind,
  });

  /// The signal name as declared.
  final String name;

  /// The declared bit width.
  final int width;

  /// The compact VCD identifier assigned at declaration.
  final String varId;

  /// The declared kind (`wire`, `reg`, `real`, ...).
  final String kind;

  @override
  bool operator ==(Object other) =>
      other is VarDef &&
      other.name == name &&
      other.width == width &&
      other.varId == varId &&
      other.kind == kind;

  @override
  int get hashCode => Object.hash(name, width, varId, kind);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'VarDef { name: ${_q(name)}, width: $width, '
      'var_id: ${_q(varId)}, kind: ${_q(kind)} }';
}

/// Generates compact printable-ASCII identifiers (`!` to `~`, then two-char…).
class _IdAllocator {
  var _next = 0;

  String alloc() {
    var n = _next;
    _next += 1;
    final chars = <int>[];
    while (true) {
      chars.add(0x21 + (n % 94));
      n ~/= 94;
      if (n == 0) {
        break;
      }
      n -= 1;
    }
    return String.fromCharCodes(chars);
  }
}

/// Streaming VCD writer. Produces a complete VCD document in a [String].
///
/// Two phases:
/// 1. **Header** — [openScope], [declare], [closeScope], [endDefinitions].
/// 2. **Body** — [time] then [valueChange] pairs.
///
/// Finalise with [finish] to retrieve the accumulated text.
final class VcdWriter {
  /// Create a new writer with the given timescale (e.g. `"1ps"`, `"1ns"`).
  VcdWriter(String timescale) : _timescale = timescale {
    _emit('\$date 2026-06-13 00:00:00 UTC \$end\n');
    _emit('\$version Silicon-Stack VCD Writer 0.1.0 \$end\n');
    _emit('\$timescale $_timescale \$end\n');
  }

  final String _timescale;
  final StringBuffer _buf = StringBuffer();
  final _IdAllocator _idAlloc = _IdAllocator();
  bool _defsEnded = false;
  int? _curTime;
  final Map<String, int> _lastValues = {};
  final Map<String, VarDef> _varDefs = {};
  int _scopeDepth = 0;

  /// Open a hierarchical scope (writes `$scope module <name> $end`).
  void openScope(String name) {
    openScopeKind(name, 'module');
  }

  /// Open a scope with an explicit kind (e.g. `"module"`, `"task"`, `"begin"`).
  void openScopeKind(String name, String kind) {
    _emit('\$scope $kind $name \$end\n');
    _scopeDepth += 1;
  }

  /// Close the current scope (writes `$upscope $end`).
  void closeScope() {
    _emit('\$upscope \$end\n');
    if (_scopeDepth > 0) {
      _scopeDepth -= 1;
    }
  }

  /// Declare a variable. Returns the compact VCD identifier for this variable.
  String declare(String name, int width, String kind) {
    if (width < 0 || width > 0xffffffff) {
      throw ArgumentError.value(
        width,
        'width',
        'must be an unsigned 32-bit value',
      );
    }
    final varId = _idAlloc.alloc();
    final def = VarDef(name: name, width: width, varId: varId, kind: kind);
    if (width > 1) {
      _emit(
        '\$var $kind $width $varId $name [${width - 1}:0] \$end\n',
      );
    } else {
      _emit('\$var $kind $width $varId $name \$end\n');
    }
    _varDefs[varId] = def;
    return varId;
  }

  /// End the definitions section (writes `$enddefinitions $end`).
  /// Called automatically before the first [time] call if not done manually.
  void endDefinitions() {
    while (_scopeDepth > 0) {
      closeScope();
    }
    _emit('\$enddefinitions \$end\n');
    _defsEnded = true;
  }

  /// Advance to simulation time `t`. Must be non-decreasing.
  ///
  /// Times above 2^63 - 1 are unrepresentable as the reference
  /// `u64` range in a Dart integer and throw [ArgumentError].
  void time(int t) {
    if (t < 0 || t > _maxInt64) {
      throw ArgumentError.value(
        t,
        't',
        'must be between 0 and 2^63 - 1',
      );
    }
    if (!_defsEnded) {
      endDefinitions();
    }
    if (_curTime != t) {
      _emit('#$t\n');
      _curTime = t;
    }
  }

  /// Emit a `$dumpvars` block with initial values for all declared variables.
  ///
  /// Variables iterate in declaration order; the reference
  /// iterates an unordered map, so multi-signal dump order is
  /// intentionally unspecified.
  void dumpInitial(Map<String, int> values) {
    if (_curTime == null) {
      time(0);
    }
    final ids = _varDefs.keys.toList();
    _emit('\$dumpvars\n');
    for (final id in ids) {
      final v = values[id] ?? 0;
      final line = _formatValueChange(id, v);
      _emit(line);
      _lastValues[id] = v;
    }
    _emit('\$end\n');
  }

  /// Emit one value change for the variable with the given `var_id`.
  /// Skips silently if the value has not changed since last emit.
  void valueChange(String varId, int value) {
    if (_lastValues[varId] == value) {
      return;
    }
    _lastValues[varId] = value;
    final line = _formatValueChange(varId, value);
    _emit(line);
  }

  /// Convenience: advance time then emit a value change.
  void valueChangeAt(int t, String varId, int value) {
    time(t);
    valueChange(varId, value);
  }

  /// Return the accumulated VCD text.
  String finish() => _buf.toString();

  /// Borrow the accumulated VCD text so far (without consuming).
  String text() => _buf.toString();

  void _emit(String s) {
    _buf.write(s);
  }

  String _formatValueChange(String varId, int value) {
    final def = _varDefs[varId];
    if (def == null) {
      return '';
    }
    if (def.kind == 'real') {
      return 'r$value $varId\n';
    }
    if (def.width == 1) {
      return '${value & 1}$varId\n';
    }
    // Shift-amount masking matches the reference release build
    // exactly (verified by probe): absurd widths wrap the
    // amount modulo 64 instead of panicking.
    final masked = value & ((1 << (def.width % 64)) - 1);
    final bits = masked.toRadixString(2);
    return 'b$bits $varId\n';
  }
}

const int _maxInt64 = 9223372036854775807;

/// A value-change event with a time, signal name, and new value.
final class SignalEvent {
  const SignalEvent({
    required this.time,
    required this.signal,
    required this.newValue,
  });

  /// The event time.
  final int time;

  /// The signal name.
  final String signal;

  /// The new value.
  final int newValue;

  @override
  bool operator ==(Object other) =>
      other is SignalEvent &&
      other.time == time &&
      other.signal == signal &&
      other.newValue == newValue;

  @override
  int get hashCode => Object.hash(time, signal, newValue);

  // No toString mirror: the reference struct derives neither
  // Debug nor Display, so there is no spelling to match.
}

/// Build the state needed to route hardware-vm-style events to a [VcdWriter].
///
/// Returns a closure that forwards events to the writer: known
/// signals map to `(time, varId, value)` records, unknown
/// signals map to null.
(int, String, int)? Function(SignalEvent) attach(
  Map<String, String> nameToVarId,
) {
  // Snapshot: the reference moves the map, so later caller
  // mutations cannot affect routing.
  final routes = Map<String, String>.from(nameToVarId);
  return (SignalEvent event) {
    final id = routes[event.signal];
    if (id == null) {
      return null;
    }
    return (event.time, id, event.newValue);
  };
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
/// display names away from Cn scalars.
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
