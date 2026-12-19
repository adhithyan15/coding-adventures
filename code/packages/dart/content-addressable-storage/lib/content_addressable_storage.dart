/// Reusable verified opaque-object store (CAS02 profile).
///
/// Start here: [VerifiedCAS] over an [ObjectBackend] with an explicitly
/// injected [HashAlgorithm]. Addresses are [Digest] values. Failures use the
/// closed vocabulary in this library: [InvalidDigest], [MissingObject],
/// [CorruptObject], [BackendError], [ObjectTooLarge].
library;

export 'src/core.dart';
export 'src/memory_backend.dart';
