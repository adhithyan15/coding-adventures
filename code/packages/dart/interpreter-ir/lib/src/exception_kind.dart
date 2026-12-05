/// Exception **kinds** — the names `throw`/`catch` match on.
///
/// The Dart lane of the reference `exception_kind` module.
library;

/// Common ancestor of every built-in trap kind.
const String trapKind = 'Trap';

/// Out-of-range `array_get`/`array_set` index.
const String trapBounds = 'Trap.Bounds';

/// `unbox` of a null `ref<T>`.
const String trapNull = 'Trap.Null';

/// Integer `div`/`mod` by zero.
const String trapDivZero = 'Trap.DivZero';

/// `real_to_int_trunc`/`real_to_int_floor` given a non-finite or
/// out-of-range operand.
const String trapConvRange = 'Trap.ConvRange';

/// Integer overflow with *defined* trapping semantics.
const String trapOverflow = 'Trap.Overflow';

/// A frontend's explicit, language-level abort with no more specific kind.
const String trapUser = 'Trap.User';

/// A read of a name that is not bound yet, or at all.
const String trapUnbound = 'Trap.Unbound';

/// The built-in trap kinds — the whole closed table, in stable-id order.
/// **Append only** — an entry's position (plus one) is its stable id.
const List<String> allTrapKinds = [
  trapBounds,
  trapNull,
  trapDivZero,
  trapConvRange,
  trapOverflow,
  trapUser,
  trapUnbound,
];

/// Catch-anything sentinel. Matches every thrown kind.
const String catchAny = '*';

/// Return `true` if a `catch` declaring [catchKind] covers a `throw`
/// of [thrownKind].
bool kindMatches(String catchKind, String thrownKind) {
  if (catchKind == catchAny) {
    return true;
  }
  if (catchKind == thrownKind) {
    return true;
  }
  if (!thrownKind.startsWith(catchKind)) {
    return false;
  }
  final rest = thrownKind.substring(catchKind.length);
  return rest.startsWith('.');
}

/// Return `true` if [kind] is one of the built-in [allTrapKinds].
bool isTrapKind(String kind) => allTrapKinds.contains(kind);

/// The stable integer id of a trap kind, or null.
///
/// Kinds are numbered from 1 in [allTrapKinds] order (0 is never an id).
int? trapKindId(String kind) {
  final i = allTrapKinds.indexOf(kind);
  return i < 0 ? null : i + 1;
}

/// The kind name for a stable id — the inverse of [trapKindId].
String? trapKindName(int id) {
  final i = id - 1;
  if (i < 0 || i >= allTrapKinds.length) {
    return null;
  }
  return allTrapKinds[i];
}
