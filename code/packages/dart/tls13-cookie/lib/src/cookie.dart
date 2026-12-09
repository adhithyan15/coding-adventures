/// Bounded TLS 1.3 cookie framing and retry echo evidence.
///
/// The Dart lane of the Rust `tls13-cookie` crate. RFC 9846
/// section 4.3.2 defines one deliberately small structure (an
/// `opaque<1..2^16-1>` vector with a two-byte length). This
/// library validates that exact shape without allocation,
/// preserves the complete borrowed wire value, and can encode
/// it into caller-owned storage. A second boundary binds the
/// cookie received in `HelloRetryRequest` to the byte-for-byte
/// copy in the retried `ClientHello`.
///
/// Cookie bytes can carry authenticated server state, even
/// though this client treats them as opaque. Renderings
/// therefore disclose neither those bytes nor their lengths.
/// This library does not authenticate cookie contents or decide
/// whether extension type 44 is legal in a message.
library;

import 'dart:typed_data';

/// Bytes occupied by the cookie vector's two-byte length prefix.
const cookieLengthPrefix = 2;

/// Largest cookie payload representable by RFC 9846's `opaque<1..2^16-1>`.
const maxCookieLength = 65535;

/// Caller-selected public work and buffering bound for one cookie.
final class CookieLimits {
  const CookieLimits._(this.maximumCookieLength);

  /// Validate a non-zero ceiling representable by the wire format.
  ///
  /// Throws [InvalidMaximumCookieLength] when the ceiling is
  /// zero or exceeds [maxCookieLength] (negatives are
  /// unrepresentable as the reference `usize` and rejected here
  /// the same way).
  factory CookieLimits(int maximumCookieLength) {
    if (maximumCookieLength <= 0 || maximumCookieLength > maxCookieLength) {
      throw const InvalidMaximumCookieLength();
    }
    return CookieLimits._(maximumCookieLength);
  }

  /// Return the validated cookie payload ceiling.
  final int maximumCookieLength;

  @override
  bool operator ==(Object other) =>
      other is CookieLimits && other.maximumCookieLength == maximumCookieLength;

  @override
  int get hashCode => maximumCookieLength.hashCode;

  @override
  String toString() =>
      'CookieLimits { maximum_cookie_length: $maximumCookieLength }';
}

/// Stable cookie failures retaining no cookie bytes, lengths, or offsets.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, CookieError>`.
sealed class CookieError implements Exception {
  const CookieError();
}

/// The configured maximum was zero or exceeded the wire maximum.
final class InvalidMaximumCookieLength extends CookieError {
  const InvalidMaximumCookieLength();

  @override
  bool operator ==(Object other) => other is InvalidMaximumCookieLength;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid maximum TLS cookie length';
}

/// Extension data did not contain a complete two-byte length.
final class TruncatedLength extends CookieError {
  const TruncatedLength();

  @override
  bool operator ==(Object other) => other is TruncatedLength;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'truncated TLS cookie length';
}

/// The declared or caller-supplied cookie payload was empty.
final class EmptyCookie extends CookieError {
  const EmptyCookie();

  @override
  bool operator ==(Object other) => other is EmptyCookie;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'empty TLS cookie';
}

/// The declared or caller-supplied payload exceeded the selected limit.
final class CookieTooLong extends CookieError {
  const CookieTooLong();

  @override
  bool operator ==(Object other) => other is CookieTooLong;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'TLS cookie exceeds the configured limit';
}

/// The declared payload did not consume the complete extension data.
final class LengthMismatch extends CookieError {
  const LengthMismatch();

  @override
  bool operator ==(Object other) => other is LengthMismatch;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'TLS cookie length mismatch';
}

/// Caller-owned output could not hold the complete encoded value.
final class OutputTooSmall extends CookieError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'output is too small for the TLS cookie';
}

/// The second ClientHello did not copy the exact retry cookie.
final class EchoMismatch extends CookieError {
  const EchoMismatch();

  @override
  bool operator ==(Object other) => other is EchoMismatch;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'retried ClientHello changed the TLS cookie';
}

/// One exact borrowed TLS 1.3 `Cookie` extension-data value.
///
/// Both views borrow the decoded input (never copied), like the
/// reference's borrows.
final class Tls13Cookie {
  const Tls13Cookie._({
    required this.extensionData,
    required this.cookie,
  });

  /// Borrow the complete canonical extension data, including its length.
  final Uint8List extensionData;

  /// Borrow the exact opaque cookie payload.
  final Uint8List cookie;

  /// Return the validated payload length.
  int get length => cookie.length;

  /// Return whether the payload is empty.
  ///
  /// A successfully constructed value is never empty.
  bool get isEmpty => cookie.isEmpty;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl: neither bytes nor lengths escape.
  @override
  String toString() => 'Tls13Cookie';

  @override
  bool operator ==(Object other) =>
      other is Tls13Cookie &&
      _bytesEqual(other.extensionData, extensionData) &&
      _bytesEqual(other.cookie, cookie);

  @override
  int get hashCode =>
      Object.hash(Object.hashAll(extensionData), Object.hashAll(cookie));
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// Decode one complete RFC 9846 `Cookie` extension-data value.
///
/// The declared length is checked against the caller's limit
/// before payload availability. A peer cannot make the caller
/// buffer an over-policy cookie merely by declaring a large
/// vector and sending no payload.
Tls13Cookie decodeCookie(
  Uint8List extensionData,
  CookieLimits limits,
) {
  if (extensionData.length < cookieLengthPrefix) {
    throw const TruncatedLength();
  }
  final declaredLength = (extensionData[0] << 8) | extensionData[1];
  _validateCookieLength(declaredLength, limits);
  if (extensionData.length - cookieLengthPrefix != declaredLength) {
    throw const LengthMismatch();
  }

  return Tls13Cookie._(
    extensionData: extensionData,
    cookie: Uint8List.view(extensionData.buffer,
        extensionData.offsetInBytes + cookieLengthPrefix, declaredLength),
  );
}

/// Encode one opaque cookie into caller-owned output.
///
/// All length and capacity checks finish before the first output
/// byte changes. Bytes after the returned exact extension-data
/// value remain untouched.
Tls13Cookie encodeCookie(
  Uint8List cookie,
  CookieLimits limits,
  Uint8List output,
) {
  _validateCookieLength(cookie.length, limits);
  final encodedLength = cookieLengthPrefix + cookie.length;
  if (output.length < encodedLength) {
    throw const OutputTooSmall();
  }

  output[0] = (cookie.length >> 8) & 0xff;
  output[1] = cookie.length & 0xff;
  output.setRange(cookieLengthPrefix, encodedLength, cookie);
  final extensionData =
      Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
  return Tls13Cookie._(
    extensionData: extensionData,
    cookie: Uint8List.view(output.buffer,
        output.offsetInBytes + cookieLengthPrefix, cookie.length),
  );
}

void _validateCookieLength(int length, CookieLimits limits) {
  if (length == 0) {
    throw const EmptyCookie();
  }
  if (length > limits.maximumCookieLength) {
    throw const CookieTooLong();
  }
}

/// Exact retry-cookie echo evidence retaining both parses.
final class EchoedCookie {
  const EchoedCookie._({
    required this.helloRetryRequest,
    required this.clientHello,
  });

  /// Borrow the exact cookie parsed from `HelloRetryRequest`.
  final Tls13Cookie helloRetryRequest;

  /// Borrow the exact cookie parsed from the retried `ClientHello`.
  final Tls13Cookie clientHello;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'EchoedCookie';
}

/// Bind one retry cookie to its exact second-ClientHello echo.
///
/// Complete canonical extension data is compared, rather than a
/// reconstructed payload. Success consumes and retains both
/// typed values.
EchoedCookie bindCookieEcho(
  Tls13Cookie helloRetryRequest,
  Tls13Cookie clientHello,
) {
  if (!_bytesEqual(
      helloRetryRequest.extensionData, clientHello.extensionData)) {
    throw const EchoMismatch();
  }
  return EchoedCookie._(
    helloRetryRequest: helloRetryRequest,
    clientHello: clientHello,
  );
}
