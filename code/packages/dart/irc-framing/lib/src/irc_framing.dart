/// Stateful byte-stream-to-line-frame converter: absorbs raw byte
/// chunks, emits complete CRLF-stripped lines.
library;

import 'dart:typed_data';

/// RFC 1459 §2.3 / RFC 2812 §2.3: a message is at most 512 bytes
/// *including* the trailing CRLF, so the content is at most 510 bytes.
const int _maxContentBytes = 510;

/// The most bytes held for one line that has not yet seen its LF.
///
/// A legal line can be 510 content bytes plus a CR whose LF has not
/// arrived yet, i.e. 511 bytes. One more byte with no LF and the line
/// can no longer be legal (SEC-011), so we stop remembering it.
const int _maxPendingBytes = _maxContentBytes + 1;

/// Stateful byte-stream-to-line-frame converter.
///
/// Feed raw socket bytes with [feed]; drain complete CRLF-stripped
/// lines with [frames]. One instance per connection.
class Framer {
  /// Creates a new framer with an empty internal buffer.
  Framer();

  final List<int> _buf = [];

  /// Length of the unterminated tail of [_buf] (bytes after the last
  /// LF). Invariant: `<= _maxPendingBytes` after every [feed].
  int _tailLen = 0;

  /// True while skipping the rest of an overlong line: everything up
  /// to and including the next LF is thrown away, unread.
  bool _discarding = false;

  /// Appends [data] to the internal buffer.
  ///
  /// Passing empty input is a safe no-op.
  ///
  /// ## Memory bound (SEC-011)
  ///
  /// The unterminated tail (bytes after the last LF) never exceeds 511
  /// bytes. When the tail passes the cap, the partial line is dropped
  /// and the framer discards input up to the next LF -- fail closed,
  /// the same silent discard that applies to a complete overlong line.
  /// Complete lines already buffered are kept; the caller bounds those
  /// by calling [frames] after each read.
  void feed(Uint8List data) {
    var rest = data;
    // Step 1: while discarding an overlong line, skip past its LF.
    if (_discarding) {
      final pos = rest.indexOf(0x0A);
      if (pos < 0) return; // still inside the overlong line
      _discarding = false;
      rest = rest.sublist(pos + 1);
    }

    // Step 2: split `rest` at its last LF. The head (through that LF)
    // completes lines and is stored; only the tail can be flooded.
    final lastLf = rest.lastIndexOf(0x0A);
    final Uint8List head;
    final Uint8List tail;
    if (lastLf >= 0) {
      head = rest.sublist(0, lastLf + 1);
      tail = rest.sublist(lastLf + 1);
    } else {
      head = Uint8List(0);
      tail = rest;
    }
    if (head.isNotEmpty) {
      _buf.addAll(head);
      _tailLen = 0;
    }

    // Step 3: store the tail only if the pending line still fits. We
    // check *before* extending so a huge single feed is never copied.
    if (_tailLen + tail.length > _maxPendingBytes) {
      final keep = _buf.length - _tailLen;
      _buf.removeRange(keep, _buf.length); // drop the partial line
      _tailLen = 0;
      _discarding = true;
    } else {
      _buf.addAll(tail);
      _tailLen += tail.length;
    }
  }

  /// Drains all complete frames from the buffer, CRLF-stripped.
  ///
  /// Lines exceeding 510 bytes are silently discarded.
  List<Uint8List> frames() {
    final result = <Uint8List>[];

    while (true) {
      // Find the first LF byte.
      final lfPos = _buf.indexOf(0x0A);
      if (lfPos < 0) break;

      // If there's a CR immediately before the LF, exclude it too.
      final contentEnd =
          (lfPos > 0 && _buf[lfPos - 1] == 0x0D) ? lfPos - 1 : lfPos;

      // Extract the frame content (excluding CR/LF).
      final line = Uint8List.fromList(_buf.sublist(0, contentEnd));

      // Remove everything up to and including the LF.
      _buf.removeRange(0, lfPos + 1);

      // Discard overlong lines (RFC 1459 §2.3).
      if (line.length > _maxContentBytes) {
        continue;
      }

      result.add(line);
    }

    // Only the unterminated tail remains in the buffer.
    _tailLen = _buf.length;
    return result;
  }

  /// Discards all buffered data.
  void reset() {
    _buf.clear();
    _tailLen = 0;
    _discarding = false;
  }

  /// The number of bytes currently held in the internal buffer.
  int get bufferSize => _buf.length;
}
