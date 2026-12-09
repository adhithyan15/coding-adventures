library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free TLS 1.3 extension-context policy for a future client.
//
// TLS extension syntax is intentionally separate from TLS extension policy.
// The extension-block lane already proves that one borrowed extension vector
// is structurally exact and duplicate-free. This package consumes that typed
// result and answers the next two questions:
//
// 1. May each recognized extension appear in this handshake message?
// 2. When a server extension is a response, did the client offer it first?
//
// The RFC 8446 Table 1 registry below is ordinary data. Callers may instead
// construct a narrower policy from their own bounded rule slice. Neither path
// decodes extension data or enables an extension's semantics.

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

/// Maximum number of caller-owned context rules inspected by one policy.
const int maxExtensionRules = 64;

/// RFC 8446 `pre_shared_key` extension type.
const int preSharedKeyExtensionType = 41;

/// RFC 8446 `cookie` extension type.
const int cookieExtensionType = 44;

/// One handshake-message context from RFC 8446 Table 1.
///
/// Declaration order is the bitmask order, matching the
/// reference representation.
enum ExtensionContext {
  /// ClientHello (`CH`). This package uses it only for the future client's
  /// outbound offer.
  clientHello,

  /// ServerHello (`SH`).
  serverHello,

  /// EncryptedExtensions (`EE`).
  encryptedExtensions,

  /// Server Certificate entry extensions (`CT`).
  certificate,

  /// Server CertificateRequest (`CR`).
  certificateRequest,

  /// Server NewSessionTicket (`NST`).
  newSessionTicket,

  /// HelloRetryRequest (`HRR`), which uses the ServerHello wire shape.
  helloRetryRequest;
}

/// A compact non-empty-or-empty set of extension contexts.
///
/// Construction exposes only named contexts, so callers cannot manufacture
/// unknown bits. An empty set is representable so [ExtensionContextPolicy]
/// can reject an incomplete caller-owned rule with a stable error.
final class ExtensionContextSet {
  const ExtensionContextSet._(this._bits);

  /// Construct the empty context set.
  const ExtensionContextSet.empty() : _bits = 0;

  /// Construct a set containing one context.
  factory ExtensionContextSet.of(ExtensionContext context) =>
      ExtensionContextSet._(1 << context.index);

  final int _bits;

  /// Return a copy of this set with one context inserted.
  ExtensionContextSet withContext(ExtensionContext context) =>
      ExtensionContextSet._(_bits | (1 << context.index));

  /// Return the union of two context sets.
  ExtensionContextSet union(ExtensionContextSet other) =>
      ExtensionContextSet._(_bits | other._bits);

  /// Return whether this set contains one context.
  bool contains(ExtensionContext context) => _bits & (1 << context.index) != 0;

  /// Return whether this set contains no contexts.
  bool get isEmpty => _bits == 0;

  @override
  bool operator ==(Object other) =>
      other is ExtensionContextSet && other._bits == _bits;

  @override
  int get hashCode => _bits;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'ExtensionContextSet { client_hello: ${contains(ExtensionContext.clientHello)}, '
      'server_hello: ${contains(ExtensionContext.serverHello)}, '
      'encrypted_extensions: ${contains(ExtensionContext.encryptedExtensions)}, '
      'certificate: ${contains(ExtensionContext.certificate)}, '
      'certificate_request: ${contains(ExtensionContext.certificateRequest)}, '
      'new_session_ticket: ${contains(ExtensionContext.newSessionTicket)}, '
      'hello_retry_request: ${contains(ExtensionContext.helloRetryRequest)} }';
}

/// One data-driven extension-type-to-context rule.
final class ExtensionContextRule {
  const ExtensionContextRule._(this.extensionType, this.contexts);

  /// Construct one rule from an exact extension-type wire value and context
  /// set. The enclosing policy rejects an empty context set.
  factory ExtensionContextRule(
    int extensionType,
    ExtensionContextSet contexts,
  ) =>
      ExtensionContextRule._(
        ExtensionType.fromWireValue(extensionType),
        contexts,
      );

  /// Return the exact extension type governed by this rule.
  final ExtensionType extensionType;

  /// Return the contexts authorized by this rule.
  final ExtensionContextSet contexts;

  /// Return whether this rule authorizes one context.
  bool allows(ExtensionContext context) => contexts.contains(context);

  @override
  bool operator ==(Object other) =>
      other is ExtensionContextRule &&
      other.extensionType == extensionType &&
      other.contexts == contexts;

  @override
  int get hashCode => Object.hash(extensionType, contexts);

  /// Byte-exact with the reference's derived `Debug`, nesting
  /// the dependency lane's own `Debug` mirror (verified
  /// byte-identical with the reference tuple form).
  @override
  String toString() => 'ExtensionContextRule { extension_type: $extensionType, '
      'contexts: $contexts }';
}

/// The complete 22-row TLS 1.3 placement table from RFC 8446 section 4.2.
///
/// Recognition here proves only that a type has a placement rule. It does not
/// mean this repository implements, enables, or semantically validates that
/// extension.
///
/// A `final` (not `const`) table: the dependency's validated
/// wire-value factory is not a const constructor, so the rows
/// mirror the reference's set-operator structure instead of
/// hand-computed bitmasks.
final List<ExtensionContextRule> standardTls13ExtensionRules =
    List<ExtensionContextRule>.unmodifiable([
  ExtensionContextRule(
    0,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    1,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    5,
    ExtensionContextSet.of(ExtensionContext.clientHello)
        .union(ExtensionContextSet.of(ExtensionContext.certificateRequest))
        .union(ExtensionContextSet.of(ExtensionContext.certificate)),
  ),
  ExtensionContextRule(
    10,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    13,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.certificateRequest),
    ),
  ),
  ExtensionContextRule(
    14,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    15,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    16,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    18,
    ExtensionContextSet.of(ExtensionContext.clientHello)
        .union(ExtensionContextSet.of(ExtensionContext.certificateRequest))
        .union(ExtensionContextSet.of(ExtensionContext.certificate)),
  ),
  ExtensionContextRule(
    19,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    20,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.encryptedExtensions),
    ),
  ),
  ExtensionContextRule(
    21,
    ExtensionContextSet.of(ExtensionContext.clientHello),
  ),
  ExtensionContextRule(
    51,
    ExtensionContextSet.of(ExtensionContext.clientHello)
        .union(ExtensionContextSet.of(ExtensionContext.serverHello))
        .union(ExtensionContextSet.of(ExtensionContext.helloRetryRequest)),
  ),
  ExtensionContextRule(
    41,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.serverHello),
    ),
  ),
  ExtensionContextRule(
    45,
    ExtensionContextSet.of(ExtensionContext.clientHello),
  ),
  ExtensionContextRule(
    42,
    ExtensionContextSet.of(ExtensionContext.clientHello)
        .union(ExtensionContextSet.of(ExtensionContext.encryptedExtensions))
        .union(ExtensionContextSet.of(ExtensionContext.newSessionTicket)),
  ),
  ExtensionContextRule(
    44,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.helloRetryRequest),
    ),
  ),
  ExtensionContextRule(
    43,
    ExtensionContextSet.of(ExtensionContext.clientHello)
        .union(ExtensionContextSet.of(ExtensionContext.serverHello))
        .union(ExtensionContextSet.of(ExtensionContext.helloRetryRequest)),
  ),
  ExtensionContextRule(
    47,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.certificateRequest),
    ),
  ),
  ExtensionContextRule(
    48,
    ExtensionContextSet.of(ExtensionContext.certificateRequest),
  ),
  ExtensionContextRule(
    49,
    ExtensionContextSet.of(ExtensionContext.clientHello),
  ),
  ExtensionContextRule(
    50,
    ExtensionContextSet.of(ExtensionContext.clientHello).union(
      ExtensionContextSet.of(ExtensionContext.certificateRequest),
    ),
  ),
]);

/// Server-originated message contexts handled by a future TLS client.
enum ServerExtensionContext {
  /// ServerHello extension block.
  serverHello,

  /// EncryptedExtensions extension block.
  encryptedExtensions,

  /// HelloRetryRequest extension block.
  helloRetryRequest,

  /// Extensions on entries in the server Certificate message.
  certificate,

  /// Server CertificateRequest extension block.
  certificateRequest,

  /// Server NewSessionTicket extension block.
  newSessionTicket;

  ExtensionContext get _placement => switch (this) {
        ServerExtensionContext.serverHello => ExtensionContext.serverHello,
        ServerExtensionContext.encryptedExtensions =>
          ExtensionContext.encryptedExtensions,
        ServerExtensionContext.helloRetryRequest =>
          ExtensionContext.helloRetryRequest,
        ServerExtensionContext.certificate => ExtensionContext.certificate,
        ServerExtensionContext.certificateRequest =>
          ExtensionContext.certificateRequest,
        ServerExtensionContext.newSessionTicket =>
          ExtensionContext.newSessionTicket,
      };

  bool get _isResponse => switch (this) {
        ServerExtensionContext.serverHello ||
        ServerExtensionContext.encryptedExtensions ||
        ServerExtensionContext.helloRetryRequest ||
        ServerExtensionContext.certificate =>
          true,
        ServerExtensionContext.certificateRequest ||
        ServerExtensionContext.newSessionTicket =>
          false,
      };
}

/// Stable payload-free failures for rule construction and context validation.
enum ExtensionContextPolicyError implements Exception {
  /// The caller supplied more than [maxExtensionRules] rules.
  tooManyRules('TLS extension context policy has too many rules'),

  /// One rule authorized no message context.
  emptyRuleContexts('TLS extension context rule has no contexts'),

  /// More than one rule governed the same extension type.
  duplicateRule('TLS extension context policy has a duplicate rule'),

  /// The selected policy had no rule for one extension type.
  unrecognizedExtension('unrecognized TLS extension'),

  /// A recognized extension appeared in a message its rule did not allow.
  forbiddenContext('TLS extension is forbidden in this message context'),

  /// A response extension did not match a ClientHello offer.
  unsolicitedExtension('TLS server extension was not offered by the client'),

  /// ClientHello carried `pre_shared_key` before another extension.
  preSharedKeyNotLast('TLS pre-shared-key extension is not last');

  const ExtensionContextPolicyError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        ExtensionContextPolicyError.tooManyRules => 'TooManyRules',
        ExtensionContextPolicyError.emptyRuleContexts => 'EmptyRuleContexts',
        ExtensionContextPolicyError.duplicateRule => 'DuplicateRule',
        ExtensionContextPolicyError.unrecognizedExtension =>
          'UnrecognizedExtension',
        ExtensionContextPolicyError.forbiddenContext => 'ForbiddenContext',
        ExtensionContextPolicyError.unsolicitedExtension =>
          'UnsolicitedExtension',
        ExtensionContextPolicyError.preSharedKeyNotLast =>
          'PreSharedKeyNotLast',
      };

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug`).
  @override
  String toString() => _display;
}

/// A validated borrowed extension-context rule table.
final class ExtensionContextPolicy {
  ExtensionContextPolicy._(List<ExtensionContextRule> rules)
      : _rules = List<ExtensionContextRule>.of(rules);

  /// Validate caller-owned rules without allocation.
  ///
  /// The rules are copied, not aliased: the reference borrow
  /// is immutable, so post-construction mutation cannot break
  /// the validated table there; the copy preserves that
  /// guarantee here (the table holds at most 64 small rules,
  /// unlike unbounded byte borrows, which stay views).
  factory ExtensionContextPolicy(List<ExtensionContextRule> rules) {
    if (rules.length > maxExtensionRules) {
      throw ExtensionContextPolicyError.tooManyRules;
    }

    for (var index = 0; index < rules.length; index++) {
      final rule = rules[index];
      if (rule.contexts.isEmpty) {
        throw ExtensionContextPolicyError.emptyRuleContexts;
      }
      for (var earlier = 0; earlier < index; earlier++) {
        if (rules[earlier].extensionType == rule.extensionType) {
          throw ExtensionContextPolicyError.duplicateRule;
        }
      }
    }

    return ExtensionContextPolicy._(rules);
  }

  final List<ExtensionContextRule> _rules;

  /// Return the number of validated rules.
  int get length => _rules.length;

  /// Return whether this fail-closed policy recognizes no extensions.
  bool get isEmpty => _rules.isEmpty;

  /// Validate the future client's outbound ClientHello extension block.
  ///
  /// The structural decoder has already rejected duplicates. This layer
  /// additionally applies the selected context table and the TLS 1.3 rule
  /// that `pre_shared_key`, if present, is the final ClientHello extension.
  void validateClientHello(ExtensionBlock block) {
    _validatePlacement(block, ExtensionContext.clientHello);

    final preSharedKey = ExtensionType.fromWireValue(
      preSharedKeyExtensionType,
    );
    if (block.find(preSharedKey) != null) {
      // A found entry proves the block is non-empty, so `.last`
      // needs no emptiness guard here.
      final entries = block.entries;
      if (entries.last.extensionType != preSharedKey) {
        throw ExtensionContextPolicyError.preSharedKeyNotLast;
      }
    }
  }

  /// Validate one server-originated extension block for a future TLS client.
  ///
  /// Response contexts bind every extension type back to the already
  /// validated ClientHello offer. RFC 8446's sole generic exception is an
  /// unsolicited `cookie` in HelloRetryRequest. CertificateRequest is a
  /// server request and NewSessionTicket is unsolicited by definition, so
  /// those contexts apply placement rules without offer binding.
  void validateServerMessage(
    ServerExtensionContext context,
    ExtensionBlock serverBlock,
    ExtensionBlock clientHello,
  ) {
    validateClientHello(clientHello);
    _validatePlacement(serverBlock, context._placement);

    if (context._isResponse) {
      final cookie = ExtensionType.fromWireValue(cookieExtensionType);
      for (final entry in serverBlock.entries) {
        final extensionType = entry.extensionType;
        final isRetryCookie =
            context == ServerExtensionContext.helloRetryRequest &&
                extensionType == cookie;
        if (!isRetryCookie && clientHello.find(extensionType) == null) {
          throw ExtensionContextPolicyError.unsolicitedExtension;
        }
      }
    }
  }

  void _validatePlacement(ExtensionBlock block, ExtensionContext context) {
    for (final entry in block.entries) {
      ExtensionContextRule? rule;
      for (final candidate in _rules) {
        if (candidate.extensionType == entry.extensionType) {
          rule = candidate;
          break;
        }
      }
      if (rule == null) {
        throw ExtensionContextPolicyError.unrecognizedExtension;
      }
      if (!rule.allows(context)) {
        throw ExtensionContextPolicyError.forbiddenContext;
      }
    }
  }

  @override
  bool operator ==(Object other) =>
      other is ExtensionContextPolicy && _rulesEqual(other._rules, _rules);

  @override
  int get hashCode => Object.hashAll(_rules);
}

bool _rulesEqual(
  List<ExtensionContextRule> a,
  List<ExtensionContextRule> b,
) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}
