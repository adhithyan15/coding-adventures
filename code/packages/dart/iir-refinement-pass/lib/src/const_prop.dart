/// Constant-propagation map for the refinement pass.
///
/// The Dart lane of the reference `const_prop` module.
///
/// For each function we make a single forward scan of the instruction list
/// and build a mapping from variable names to compile-time integer values.
/// A variable name `v` is entered in the map if and only if **exactly one**
/// `const` instruction in the function writes an integer literal to
/// `dest = v`. If a second `const` writes to the same destination we
/// **evict** the entry (conservative: we no longer know the compile-time
/// value). We also skip any `const` whose source is not an integer.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

/// A compile-time integer-constant map for a single function.
///
/// Built by [buildConstMap]. The checker uses it to turn an [iir.OpVar]
/// into concrete evidence when the variable is provably a constant integer.
/// [BigInt] plays the reference's `i128`.
typedef ConstMap = Map<String, BigInt>;

/// Scan [func]'s instruction list once and return every variable that is
/// unconditionally assigned a single compile-time integer literal.
///
/// When `op == 'const'`, `dest == name`, and `srcs[0]` is an [iir.OpInt]:
/// the first occurrence inserts `name → value`, and a second (or later)
/// occurrence evicts `name`. All other instructions are ignored.
///
/// The result is a stable, read-only snapshot; the caller uses it while
/// checking call sites and return sites in the same function.
Map<String, BigInt> buildConstMap(iir.IIRFunction func) {
  // Track which names we have already seen (for eviction on duplicates).
  final seen = <String, bool>{}; // true = evicted
  final map = <String, BigInt>{};

  for (final instr in func.instructions) {
    // Only `const` instructions contribute to the literal map.
    if (instr.op != 'const') {
      continue;
    }

    // The destination register must be named.
    final name = instr.dest;
    if (name == null) {
      continue;
    }

    // The source must be an integer literal.
    if (instr.srcs.isEmpty) {
      continue;
    }
    final src = instr.srcs.first;
    if (src is! iir.OpInt) {
      continue;
    }
    final value = BigInt.from(src.value);

    // Eviction rule: a second const to the same dest removes the entry.
    final state = seen[name];
    if (state == null) {
      // First time: record and enter into map.
      seen[name] = false;
      map[name] = value;
    } else if (!state) {
      // Second time: evict — mark as seen-evicted, remove from map.
      seen[name] = true;
      map.remove(name);
    }
    // Else: already evicted; nothing to do.
  }

  return map;
}
