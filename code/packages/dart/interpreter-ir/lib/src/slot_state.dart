/// `SlotState` and `SlotKind` — the V8 Ignition-style feedback slot.
///
/// The Dart lane of the reference `slot_state` module.
library;

/// Maximum number of distinct types to track before going megamorphic.
const int maxPolymorphicObservations = 4;

/// The four states of a feedback slot's type profile.
///
/// The progression is strictly monotonic: a slot only moves forward.
enum SlotKind {
  /// Never reached; slot was just allocated.
  Uninitialized,

  /// Exactly one type seen across all observations.
  Monomorphic,

  /// Two to four distinct types seen.
  Polymorphic,

  /// Five or more distinct types seen (observations discarded).
  Megamorphic,
}

/// Runtime type-profile for one feedback slot.
class SlotState {
  /// Create a new, uninitialised feedback slot.
  SlotState() : observations = [];

  /// Current IC state.
  SlotKind kind = SlotKind.Uninitialized;

  /// Ordered list of distinct type strings seen so far.
  final List<String> observations;

  /// Total number of observations recorded (including revisits).
  int count = 0;

  /// Advance the state machine by one observation.
  void record(String typeName) {
    // u32 wrapping count (matches release-mode Rust; 4B observations
    // is not a real-world input).
    count = (count + 1) & 0xFFFFFFFF;

    // MEGAMORPHIC is terminal — no further state updates.
    if (kind == SlotKind.Megamorphic) {
      return;
    }

    // If we've already seen this type, just bump the count (done above).
    if (observations.any((t) => t == typeName)) {
      return;
    }

    // First time seeing `type_name` — will we transition?
    if (observations.length >= maxPolymorphicObservations) {
      // Fifth distinct type: discard the observation list to cap memory
      // and mark the slot megamorphic.
      observations.clear();
      kind = SlotKind.Megamorphic;
      return;
    }

    observations.add(typeName);

    // Re-derive the kind from the list length.
    kind = observations.length == 1
        ? SlotKind.Monomorphic
        : SlotKind.Polymorphic;
  }

  /// Return `true` when the slot has enough data to JIT-specialise on.
  bool isSpecialisable() => kind == SlotKind.Monomorphic;

  /// Return `true` when the slot has gone megamorphic.
  bool isMegamorphic() => kind == SlotKind.Megamorphic;

  /// Return the single type string for a `Monomorphic` slot, else null.
  String? dominantType() {
    if (kind == SlotKind.Monomorphic) {
      return observations.isEmpty ? null : observations.first;
    }
    return null;
  }
}
