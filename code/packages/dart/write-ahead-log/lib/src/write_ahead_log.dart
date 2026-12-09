library;

// SPDX-License-Identifier: Apache-2.0
//
// Length-prefixed write-ahead log over files.
//
// Each record is a little-endian u32 length followed by that
// many bytes; every append is flushed for durability. Reads
// return null at a clean end of file (including a torn
// 1–3-byte length prefix, exactly like `read_exact`) and throw
// a [FileSystemException] on a torn record body.
//
// Fidelity notes: the reference holds its files open for the
// handle's lifetime (closed by `Drop`); Dart has no
// destructors, so each operation opens, seeks, and closes,
// with the constructors eagerly validating (creating, for the
// writer) so error timing matches: a bad writer path throws at
// construction, a missing file throws at reader construction.
// All failures share the [FileSystemException] channel, the
// Dart counterpart of `io::Error`. Record lengths mask to 32
// bits exactly like the reference `as u32` wrap.

import 'dart:io';
import 'dart:typed_data';

/// Appends length-prefixed byte records to a file.
final class WalWriter {
  /// Open (creating) the log file for appending.
  ///
  /// Throws a [FileSystemException] when the file cannot be
  /// created or opened, exactly when the reference constructor
  /// fails.
  WalWriter(String path) : _path = path {
    File(_path).openSync(mode: FileMode.append).closeSync();
  }

  final String _path;

  /// Append a generic byte record to the WAL.
  ///
  /// Prefixes the data with a u32 length and flushes.
  void appendRecord(List<int> data) {
    // `as u32` wrap, exact for every length.
    final length = data.length & 0xffffffff;
    final file = File(_path).openSync(mode: FileMode.append);
    try {
      file.writeFromSync([
        length & 0xff,
        (length >> 8) & 0xff,
        (length >> 16) & 0xff,
        (length >> 24) & 0xff,
      ]);
      file.writeFromSync(data);
      file.flushSync();
    } finally {
      file.closeSync();
    }
  }
}

/// Reads length-prefixed byte records from a file.
final class WalReader {
  /// Open the log file for reading.
  ///
  /// Throws a [FileSystemException] when the file cannot be
  /// opened, exactly when the reference constructor fails.
  WalReader(String path) : _path = path {
    File(_path).openSync().closeSync();
  }

  final String _path;
  int _position = 0;

  /// Read the next record from the WAL.
  ///
  /// Returns null at end of file. Throws a
  /// [FileSystemException] when a record body is torn.
  Uint8List? readNext() {
    final file = File(_path).openSync();
    try {
      file.setPositionSync(_position);
      // `read_exact` over the length: any shortfall (clean EOF
      // or a torn 1–3-byte prefix) answers null.
      final prefix = _readExactly(file, 4);
      if (prefix == null) {
        _position = file.positionSync();
        return null;
      }
      final length =
          prefix[0] | (prefix[1] << 8) | (prefix[2] << 16) | (prefix[3] << 24);
      // `read_exact` over the body: a shortfall is an error.
      final body = _readExactly(file, length);
      _position = file.positionSync();
      if (body == null) {
        throw FileSystemException(
          'failed to fill whole buffer: truncated record body',
          _path,
        );
      }
      return body;
    } finally {
      file.closeSync();
    }
  }

  /// Read exactly [count] bytes, or null on end of file.
  Uint8List? _readExactly(RandomAccessFile file, int count) {
    final bytes = BytesBuilder();
    var remaining = count;
    while (remaining > 0) {
      // Bounded chunks: `read_exact` never allocates the whole
      // span up front, and a hostile declared length must not
      // turn into a giant allocation (or a short-read throw
      // that skips the end-of-file position update).
      final want = remaining > 65536 ? 65536 : remaining;
      final chunk = file.readSync(want);
      if (chunk.isEmpty) {
        return null;
      }
      bytes.add(chunk);
      remaining -= chunk.length;
    }
    return bytes.takeBytes();
  }
}
