/// Visitor traits used by the GC and root scanner.
///
/// The Dart lane of the reference `visitor` module.
///
/// `RootVisitor.visitRoot` takes a [RootSlot] instead of a raw
/// pointer: Dart has no addressable memory, so the mutable slot
/// object plays the "live `Value` slot" role (readable and
/// writable, never retained past the call).
library;

/// A live `Value` slot handed to [RootVisitor.visitRoot].
///
/// Models the reference's `*mut u64` location: readable and
/// writable through [value]. Implementations must not retain the
/// slot past the call.
class RootSlot {
  /// Create a slot holding [value] (a 64-bit value word).
  RootSlot(this.value);

  /// The live word.
  int value;
}

/// Visitor passed to trace methods.
///
/// The binding calls [visitValue] once for each reference field it
/// finds. Words are 64-bit machine words (`int` here).
abstract class ValueVisitor {
  /// Called by the binding for each reference encountered.
  void visitValue(int raw);
}

/// Visitor passed to the runtime's root-scanning entry point.
///
/// Called once per live root location. Copying collectors
/// read+write through the slot to forward; mark-sweep collectors
/// only read.
abstract class RootVisitor {
  /// Called by the runtime for each root location.
  void visitRoot(RootSlot location);
}
