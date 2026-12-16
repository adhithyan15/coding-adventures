/// Select CAS02 backends behind the ObjectBackend interface.
///
/// [openBackend] is the only selection point: callers name a profile and get
/// an [ObjectBackend]. Platform probing and every construction detail live
/// here, so neither the [VerifiedCAS] facade nor any backend changes when a
/// profile is added. Dart exposes one portable file backend: `auto` selects
/// it on every host, and the `linux`/`macos` profile names are rejected with
/// a message pointing at `file`, so no caller can mistake this lane for the
/// descriptor-held Linux profile.
library;

import 'core.dart';
import 'file_backend.dart';
import 'memory_backend.dart';

/// Return an [ObjectBackend] for [profile] without touching backends.
///
/// Profiles: `auto` (this host's file backend), `file`, `memory`. File
/// profiles need an explicit existing [root] and [maxObjectBytes].
ObjectBackend openBackend(
    {String profile = 'auto', String? root, int? maxObjectBytes}) {
  switch (profile) {
    case 'memory':
      return MemoryBackend();
    case 'file':
    case 'auto':
      return _file(root, maxObjectBytes, profile);
    case 'linux':
    case 'macos':
      throw ArgumentError(
          'Dart exposes one portable file backend; use "file", not "$profile".',
          'profile');
    default:
      throw ArgumentError('unknown backend profile: "$profile".', 'profile');
  }
}

FileBackend _file(String? root, int? maxObjectBytes, String profile) {
  if (root == null) {
    throw ArgumentError(
        '"$profile" backend requires an explicit root.', 'root');
  }
  if (maxObjectBytes == null) {
    throw ArgumentError('"$profile" backend requires explicit maxObjectBytes.',
        'maxObjectBytes');
  }
  return FileBackend(root, maxObjectBytes: maxObjectBytes);
}
