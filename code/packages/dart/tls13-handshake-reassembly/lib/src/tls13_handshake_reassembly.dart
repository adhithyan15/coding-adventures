library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 handshake reassembly.
//
// TLS record boundaries do not align with handshake-message boundaries. This
// library retains one message across already authenticated record-content
// fragments in caller-owned storage. It stops exactly at the first completed
// message so ownership and ordering of a coalesced tail remain with the caller.
//
// The caller is responsible for authenticating protected records and accepting
// their inner handshake content type before passing bytes here. This library
// does not process records, sequence handshake states, update a transcript,
// parse a message body, or perform cryptography or I/O.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';

/// Minimum caller-owned storage needed to retain a handshake header.
const int tls13HandshakeReassemblyMinStorageLength = tls13HandshakeHeaderLength;

/// Stable, payload-free failure categories for reassembler construction and use.
sealed class ReassemblyErrorKind {
  const ReassemblyErrorKind();
}

/// Caller-owned storage could not hold the four-byte handshake header.
final class StorageTooSmall extends ReassemblyErrorKind {
  const StorageTooSmall();

  @override
  bool operator ==(Object other) => other is StorageTooSmall;

  @override
  int get hashCode => 0;
}

/// A policy-valid declared message could not fit caller-owned storage.
final class MessageTooLargeForStorage extends ReassemblyErrorKind {
  const MessageTooLargeForStorage();

  @override
  bool operator ==(Object other) => other is MessageTooLargeForStorage;

  @override
  int get hashCode => 1;
}

/// The completed header or message failed handshake framing policy.
final class HandshakeFraming extends ReassemblyErrorKind {
  const HandshakeFraming(this.kind);

  final HandshakeErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is HandshakeFraming && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// One redacted handshake-reassembly failure.
///
/// The value retains only a stable category. It never stores record content,
/// initialized storage, a wire type, a declared length, or a message body.
final class ReassemblyError implements Exception {
  const ReassemblyError(this.kind);

  final ReassemblyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is ReassemblyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() => 'TLS 1.3 handshake reassembly error ${_debugKind(kind)}';

  static String _debugKind(ReassemblyErrorKind kind) => switch (kind) {
        StorageTooSmall() => 'StorageTooSmall',
        MessageTooLargeForStorage() => 'MessageTooLargeForStorage',
        HandshakeFraming(:final kind) =>
          'HandshakeFraming(${_framingName(kind)})',
      };

  /// Dependency `{:?}` re-spelling. The switch is exhaustive: a
  /// new dependency kind is a compile error here, never a
  /// silent mis-rendering.
  static String _framingName(HandshakeErrorKind kind) => switch (kind) {
        HandshakeErrorKind.emptyHandshakeTypePolicy =>
          'EmptyHandshakeTypePolicy',
        HandshakeErrorKind.duplicateHandshakeType => 'DuplicateHandshakeType',
        HandshakeErrorKind.bodyLimitOutOfRange => 'BodyLimitOutOfRange',
        HandshakeErrorKind.truncatedHeader => 'TruncatedHeader',
        HandshakeErrorKind.unknownHandshakeType => 'UnknownHandshakeType',
        HandshakeErrorKind.disallowedHandshakeType => 'DisallowedHandshakeType',
        HandshakeErrorKind.bodyTooLong => 'BodyTooLong',
        HandshakeErrorKind.truncatedBody => 'TruncatedBody',
        HandshakeErrorKind.trailingData => 'TrailingData',
        HandshakeErrorKind.outputTooSmall => 'OutputTooSmall',
      };
}

/// Result of consuming one authenticated record-content fragment.
///
/// `consumed` is always the exact prefix copied from the current input.
sealed class ReassemblyProgress {
  const ReassemblyProgress();

  /// Return the exact input prefix consumed by this push.
  int get consumed;

  /// Return whether this push completed one message.
  bool get isComplete;
}

/// The current message is incomplete and the entire reported prefix is held.
final class ReassemblyIncomplete extends ReassemblyProgress {
  const ReassemblyIncomplete(this.consumed);

  /// Bytes consumed from this call's input.
  @override
  final int consumed;

  @override
  bool get isComplete => false;

  @override
  bool operator ==(Object other) =>
      other is ReassemblyIncomplete && other.consumed == consumed;

  @override
  int get hashCode => consumed;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ReassemblyProgress::Incomplete';
}

/// One complete, policy-authorized handshake message is available.
final class ReassemblyComplete extends ReassemblyProgress {
  const ReassemblyComplete({
    required this.consumed,
    required this.message,
  });

  /// Bytes consumed from this call's input.
  @override
  final int consumed;

  /// Exact header-plus-body bytes retained in caller-owned storage.
  final Tls13HandshakeMessage message;

  @override
  bool get isComplete => true;

  @override
  bool operator ==(Object other) =>
      other is ReassemblyComplete &&
      other.consumed == consumed &&
      other.message == message;

  @override
  int get hashCode => Object.hash(consumed, message);

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ReassemblyProgress::Complete';
}

/// Allocation-free retention for one TLS 1.3 handshake message.
///
/// The storage remains caller-owned. Only the initialized prefix is ever read,
/// and that prefix is cleared before it is abandoned or reused. There is
/// deliberately no custom rendering: the reference type omits `Debug` so
/// accidental diagnostics cannot print buffered wire bytes or length-derived
/// state. Likewise there is no destructor clearing: Dart has no destructors,
/// so [reset] is the explicit clearing API.
final class Tls13HandshakeReassembler {
  /// Construct a reassembler over caller-owned fixed storage.
  factory Tls13HandshakeReassembler(
    Tls13HandshakePolicy policy,
    Uint8List storage,
  ) {
    if (storage.length < tls13HandshakeReassemblyMinStorageLength) {
      throw const ReassemblyError(StorageTooSmall());
    }
    return Tls13HandshakeReassembler._(
      policy: policy,
      storage: storage,
    );
  }

  Tls13HandshakeReassembler._({
    required this.policy,
    required this.storage,
  });

  final Tls13HandshakePolicy policy;
  final Uint8List storage;
  var _bufferedLength = 0;
  int? _targetLength;
  var _complete = false;

  /// Consume bytes from one already authenticated handshake-content fragment.
  ///
  /// This method stops at the first complete message. The caller must retain
  /// `input[progress.consumed..]` and submit that tail only after it has
  /// processed the returned message. Calling this method again after a
  /// complete result starts the next message and clears the previous encoding.
  ///
  /// A framing or capacity failure clears the buffered prefix and consumes the
  /// current message logically; a TLS state machine should treat that failure
  /// as fatal rather than retry attacker-controlled bytes under another policy.
  ReassemblyProgress pushAuthenticatedRecordContent(Uint8List input) {
    if (_complete) {
      _clearBuffered();
    }

    var consumed = 0;
    if (_bufferedLength < tls13HandshakeHeaderLength) {
      final needed = tls13HandshakeHeaderLength - _bufferedLength;
      final copied = needed < input.length ? needed : input.length;
      final destinationEnd = _bufferedLength + copied;
      storage.setRange(
        _bufferedLength,
        destinationEnd,
        Uint8List.sublistView(input, 0, copied),
      );
      _bufferedLength = destinationEnd;
      consumed = copied;

      if (_bufferedLength < tls13HandshakeHeaderLength) {
        return ReassemblyIncomplete(consumed);
      }
    }

    if (_targetLength == null) {
      try {
        decodeTls13HandshakePrefix(
          policy,
          Uint8List.sublistView(storage, 0, tls13HandshakeHeaderLength),
        );
      } on HandshakeError catch (error) {
        if (error.kind != HandshakeErrorKind.truncatedBody) {
          final kind = error.kind;
          _clearBuffered();
          throw ReassemblyError(HandshakeFraming(kind));
        }
      }

      final bodyLength = _decodeHeaderBodyLength(
        storage[1],
        storage[2],
        storage[3],
      );
      final targetLength = tls13HandshakeHeaderLength + bodyLength;
      if (targetLength > storage.length) {
        _clearBuffered();
        throw const ReassemblyError(MessageTooLargeForStorage());
      }
      _targetLength = targetLength;
    }

    // A complete validated header always establishes a target
    // length, so the reference's `expect` is infallible here.
    final targetLength = _targetLength!;
    if (_bufferedLength < targetLength) {
      final needed = targetLength - _bufferedLength;
      final availableLength = input.length - consumed;
      final copied = needed < availableLength ? needed : availableLength;
      final destinationEnd = _bufferedLength + copied;
      storage.setRange(
        _bufferedLength,
        destinationEnd,
        Uint8List.sublistView(input, consumed, consumed + copied),
      );
      _bufferedLength = destinationEnd;
      consumed += copied;
    }

    if (_bufferedLength < targetLength) {
      return ReassemblyIncomplete(consumed);
    }

    _complete = true;
    // Infallible: the header already passed policy validation
    // and exactly its declared bytes are buffered, so exact
    // decoding cannot fail. The call is intentionally
    // unguarded: a failure here would be a dependency bug, and
    // the reference `expect` panics rather than wrapping it.
    final message = decodeTls13Handshake(
      policy,
      Uint8List.sublistView(storage, 0, targetLength),
    );
    return ReassemblyComplete(consumed: consumed, message: message);
  }

  /// Abandon the current message and clear every initialized storage byte.
  void reset() {
    _clearBuffered();
  }

  void _clearBuffered() {
    storage.fillRange(0, _bufferedLength, 0);
    _bufferedLength = 0;
    _targetLength = null;
    _complete = false;
  }
}

int _decodeHeaderBodyLength(int high, int middle, int low) =>
    (high << 16) | (middle << 8) | low;
