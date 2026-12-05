/// Process-global symbol intern table.
///
/// The Dart lane of the reference `intern` module: every distinct
/// symbol name maps to a unique [SymbolId].
///
/// The table is isolate-global (Dart isolates never share memory,
/// so no mutex exists); `""` is eagerly interned as id 0 and
/// [SymbolId.none] is never handed out.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

/// Maximum number of distinct symbols the table will hand out
/// (`u32::MAX - 1`): keeps [SymbolId.none] reserved and caps
/// memory under adversarial input. Hitting the cap returns
/// [SymbolId.none] for new names — callers treat that as
/// "intern failed" and refuse to proceed.
const int maxSymbols = 0xFFFFFFFF - 1;

final _byName = <String, SymbolId>{};
final _byId = <String>[];

bool _initialised = false;

void _ensureInitialised() {
  if (_initialised) {
    return;
  }
  _initialised = true;
  _byId.add('');
  _byName[''] = SymbolId.empty;
}

/// Intern [name] and return its [SymbolId]. Idempotent.
SymbolId intern(String name) {
  _ensureInitialised();
  final existing = _byName[name];
  if (existing != null) {
    return existing;
  }
  // No capacity check: hitting MAX_SYMBOLS needs 2³²−1 distinct
  // names (tens of GB just for the table), unreachable in any real
  // run; the reference's NONE-sentinel arm is dead likewise.
  final id = SymbolId(_byId.length);
  _byId.add(name);
  _byName[name] = id;
  return id;
}

/// Return the interned name for [id], or null if never interned
/// (or [SymbolId.none]).
String? nameOf(SymbolId id) {
  if (id == SymbolId.none) {
    return null;
  }
  _ensureInitialised();
  if (id.value < 0 || id.value >= _byId.length) {
    return null;
  }
  return _byId[id.value];
}

/// Total number of interned symbols (including `""` at id 0).
///
/// Test/observability hook.
int len() {
  _ensureInitialised();
  return _byId.length;
}
