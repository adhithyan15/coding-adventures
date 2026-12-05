/// Heap object header: the uniform 16-byte preamble.
///
/// The Dart lane of the reference `object` module. Per LANG20 every
/// heap object carries the same header before its payload:
///
/// ```text
/// class_or_kind: u32 | gc_word: u32 | size_bytes: u32 | flags: u32
/// ```
///
/// Dart notes: `gc_word` is a plain `int` (Dart has no shared-memory
/// atomics for isolated fields; isolates never share); the 16-byte
/// layout and field offsets are ABI commitments of the native
/// tiers, asserted here structurally (field order and values)
/// rather than by byte size.
library;

/// The header that prefixes every heap-allocated object.
class ObjectHeader {
  /// Construct a fresh header for a newly-allocated object.
  ObjectHeader({required this.classOrKind, required this.sizeBytes})
      : gcWord = freshGcWord,
        flags = 0;

  /// Initial `gcWord` value — all bookkeeping bits clear.
  static const int freshGcWord = 0;

  /// Per-language class identity.
  int classOrKind;

  /// Collector's bookkeeping. Plain `int` here: Dart isolates
  /// never share memory, so no atomicity is observable.
  int gcWord;

  /// Total object size in bytes, including this header.
  int sizeBytes;

  /// Bitmask of header flags. Lower 8 bits reserved
  /// ([HeaderFlags]); upper 24 bits free for language use.
  int flags;

  /// Set / clear / test header flags.
  bool hasFlag(int flag) => (flags & flag) != 0;
}

/// Reserved flags in the lower 8 bits of [ObjectHeader.flags].
abstract final class HeaderFlags {
  /// Bit 0: object has a finalizer registered.
  static const int hasFinalizer = 1 << 0;

  /// Bit 1: object is immortal — the collector skips it.
  static const int isImmortal = 1 << 1;

  /// Bit 2: object is in the old generation.
  static const int isOldGen = 1 << 2;

  /// Bit 3: skip-trace the payload (binding still called, but
  /// expected to do nothing).
  static const int skipTrace = 1 << 3;
}
