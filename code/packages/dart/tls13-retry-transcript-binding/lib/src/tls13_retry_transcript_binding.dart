library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact-message TLS 1.3 HelloRetryRequest transcript composition.
//
// This package constructs a transcript only from the four decoded messages
// retained by `BoundServerHelloRetrySelection`. It accepts no detached
// message bytes or cipher-suite policy and grants no handshake or transport
// authority.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';

const int _clientHelloHandshakeType = 1;
const int _serverHelloHandshakeType = 2;

/// One selected retry transcript attached to its exact retained messages.
final class BoundRetryTranscript {
  const BoundRetryTranscript._(this._messages, this._transcript);

  final BoundServerHelloRetrySelection _messages;
  final SelectedTls13Transcript _transcript;

  /// Borrow the exact four-message selection proof.
  BoundServerHelloRetrySelection get messages => _messages;

  /// Borrow the selected repository-owned transcript state.
  SelectedTls13Transcript get transcript => _transcript;

  /// Reconstruct a fresh selected state from the retained exact messages.
  ///
  /// The original validated transcript policy is selected internally. No
  /// detached message, policy, suite, hash, or snapshot enters this path.
  SelectedTls13Transcript reconstructTranscript() =>
      bindRetryTranscript(_messages, _transcript.policy).transcript;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundRetryTranscript { messages: "[RETAINED]", transcript: "[RETAINED]" }';
}

/// Construct the exact selected transcript for one retained retry sequence.
///
/// The transcript is local until every update succeeds, so a policy or hash
/// failure cannot expose a partially advanced state.
BoundRetryTranscript bindRetryTranscript(
  BoundServerHelloRetrySelection messages,
  TranscriptPolicy policy,
) {
  final retry = messages.retry.selection;
  final finalSelection = messages.serverHello.selection;

  final pending = PendingTls13Transcript(policy);
  _updatePendingHandshake(
    pending,
    _clientHelloHandshakeType,
    retry.clientHello.body,
  );

  final transcript = pending.select(retry.cipherSuite);
  transcript.applyHelloRetryRequest();
  _updateSelectedHandshake(
    transcript,
    _serverHelloHandshakeType,
    retry.serverHello.encoded,
  );
  _updateSelectedHandshake(
    transcript,
    _clientHelloHandshakeType,
    finalSelection.clientHello.body,
  );
  _updateSelectedHandshake(
    transcript,
    _serverHelloHandshakeType,
    finalSelection.serverHello.encoded,
  );

  return BoundRetryTranscript._(messages, transcript);
}

void _updatePendingHandshake(
  PendingTls13Transcript transcript,
  int messageType,
  Uint8List body,
) {
  final header = _handshakeHeader(messageType, body.length);
  transcript.update(header);
  transcript.update(body);
}

void _updateSelectedHandshake(
  SelectedTls13Transcript transcript,
  int messageType,
  Uint8List body,
) {
  final header = _handshakeHeader(messageType, body.length);
  transcript.update(header);
  transcript.update(body);
}

Uint8List _handshakeHeader(int messageType, int bodyLength) {
  // Decoded TLS 1.3 handshake bodies are far below 2^24 bytes,
  // so the reference's `u32` conversion and debug assertion
  // are dead: the length always fits, and the masking below
  // is total over ints regardless.
  return Uint8List.fromList([
    messageType,
    (bodyLength >> 16) & 0xff,
    (bodyLength >> 8) & 0xff,
    bodyLength & 0xff,
  ]);
}
