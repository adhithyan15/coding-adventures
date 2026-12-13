/// Path-based CAS02 file backend: one portable implementation for every host.
///
/// Layout matches all other CAS02 file backends (`<root>/<algorithm>/<hex>`)
/// so blobs are interchangeable across languages. Explicit deltas versus the
/// descriptor-held Linux profile, all consequences of `dart:io` offering no
/// directory descriptors, no-follow opens, or hard links:
///
/// * The root is re-checked (existence plus directory-ness) on every
///   operation instead of pinned by descriptor. There is no `st_ino`
///   equivalent to check against.
/// * Publication is check-then-rename. Same-address writers always carry
///   identical bytes (the address derives from content), so the race is
///   unobservable except under hash collision, which the spec assumes away.
/// * Symlinks anywhere on the object path refuse loudly; dangling links read
///   as refused, never as missing.
///
/// Staged temporaries (`.pending-<counter>`) use exclusive create with a
/// bounded 64-attempt retry per the spec; only an owned temporary is ever
/// removed. Bytes are flushed before publication. Reads stream bounded, so
/// at most `maxBytes + 1` is ever allocated and growth races trip the bound
/// instead of the allocator; anything that still slips through fails hashing
/// at the facade.
///
/// Deployment requirement: restrict store-root writes to the owner.
/// `dart:io` offers no no-follow opens or directory descriptors, so every
/// residual check-then-act window needs directory-write access to exploit.
library;

import 'dart:io';
import 'dart:typed_data';

import 'core.dart';

// Chosen read quantum for the bounded streaming read below.
const int _readQuantum = 65536;

/// Exclusive-create attempts before staging gives up (spec: bounded 64).
const int _stageAttempts = 64;

/// Path-based file backend over an explicitly bound root.
class FileBackend implements ObjectBackend {
  FileBackend(String root, {required int maxObjectBytes})
      : _root = root,
        _maxBytes = maxObjectBytes {
    if (maxObjectBytes <= 0) {
      throw ArgumentError('maxObjectBytes must be a positive integer');
    }
    _liveRoot();
  }

  final String _root;
  final int _maxBytes;
  int _counter = 0;
  bool _closed = false;

  /// Whether [close] has been called.
  bool get closed => _closed;

  /// Release the binding; repeat safely.
  void close() {
    _closed = true;
  }

  String get _separator => Platform.pathSeparator;

  String _liveRoot() {
    if (_closed) {
      throw BackendError('file backend is closed');
    }
    if (FileSystemEntity.typeSync(_root, followLinks: false) !=
        FileSystemEntityType.directory) {
      throw BackendError('backend root must be an existing directory');
    }
    return _root;
  }

  Directory _ensureNamespace(Digest address) {
    final dir = Directory('${_liveRoot()}$_separator${address.algorithm}');
    try {
      dir.createSync();
    } on FileSystemException {
      // May already exist; verified below either way.
    }
    if (FileSystemEntity.typeSync(dir.path, followLinks: false) !=
        FileSystemEntityType.directory) {
      throw BackendError('namespace is not a directory');
    }
    return dir;
  }

  Uint8List? _readFile(String path) {
    final type = FileSystemEntity.typeSync(path, followLinks: false);
    if (type == FileSystemEntityType.notFound) {
      return null;
    }
    if (type != FileSystemEntityType.file) {
      throw BackendError('object is not a regular file');
    }
    // Bounded streaming read: no stat-then-read gap for a concurrent
    // writer to grow through. At most maxBytes + 1 is ever allocated,
    // and the bound trips with the witnessed size.
    final out = BytesBuilder();
    var remaining = _maxBytes + 1;
    final input = File(path).openSync();
    try {
      while (true) {
        final want = remaining < _readQuantum ? remaining : _readQuantum;
        final chunk = input.readSync(want);
        if (chunk.isEmpty) {
          break;
        }
        out.add(chunk);
        remaining -= chunk.length;
        if (remaining <= 0) {
          throw ObjectTooLarge(_maxBytes + 1, _maxBytes);
        }
      }
    } finally {
      input.closeSync();
    }
    return out.takeBytes();
  }

  void _writeTemp(File staged, Uint8List data) {
    final out = staged.openSync(mode: FileMode.write);
    try {
      out.writeFromSync(data);
      out.flushSync();
    } finally {
      out.closeSync();
    }
  }

  @override
  Uint8List? read(Digest address) {
    return _readFile(
        '${_liveRoot()}$_separator${address.algorithm}$_separator${address.hex}');
  }

  @override
  Uint8List putIfAbsent(Digest address, Uint8List data) {
    if (data.length > _maxBytes) {
      throw ObjectTooLarge(data.length, _maxBytes);
    }
    final namespace = _ensureNamespace(address);
    final finalPath = '${namespace.path}$_separator${address.hex}';
    final existing = _readFile(finalPath);
    if (existing != null) {
      return existing;
    }
    for (var attempt = 0; attempt < _stageAttempts; attempt++) {
      _counter++;
      final staged = File('${namespace.path}$_separator.pending-$_counter');
      try {
        staged.createSync(exclusive: true);
      } on FileSystemException {
        continue;
      }
      try {
        _writeTemp(staged, data);
        final raced = _readFile(finalPath);
        if (raced != null) {
          return raced;
        }
        staged.renameSync(finalPath);
        return Uint8List.fromList(data);
      } finally {
        if (staged.existsSync()) {
          staged.deleteSync();
        }
      }
    }
    throw BackendError('could not stage object after $_stageAttempts attempts');
  }
}
