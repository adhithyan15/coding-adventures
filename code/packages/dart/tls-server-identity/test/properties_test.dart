/// Property tests for `coding_adventures_tls_server_identity`, using the
/// in-lane `pbt` package: IP display round-trips, valid-name acceptance,
/// wildcard shape, ASCII case folding, the closed error vocabulary over
/// hostile text, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls_server_identity/tls_server_identity.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

Gen<String> oneOfChars(String pool) =>
    Gen.oneOf(pool.split('').map(Gen.constant).toList());

const _alnum = 'abcdefghijklmnopqrstuvwxyz0123456789';
const _labelMid = 'abcdefghijklmnopqrstuvwxyz0123456789-';

/// A valid DNS label: alnum ends, alnum/hyphen middle, length 1..10.
Gen<String> genLabel() => Gen.integer(BigInt.from(1), BigInt.from(10))
        .map((i) => i.toInt())
        .flatMap((len) {
      if (len == 1) {
        return oneOfChars(_alnum);
      }
      return Gen.tuple3(
        oneOfChars(_alnum),
        Gen.list(len - 2, len - 2, oneOfChars(_labelMid)),
        oneOfChars(_alnum),
      ).map((t) => '${t.$1}${t.$2.join()}${t.$3}');
    });

/// A valid DNS reference: 1..4 labels (total length stays under the limit).
Gen<String> genDnsName() =>
    Gen.list(1, 4, genLabel()).map((labels) => labels.join('.'));

/// Hostile text soup: DNS-adjacent punctuation plus out-of-alphabet noise.
Gen<String> hostileIdentity(int minLen, int maxLen) {
  const pieces = [
    'a',
    'Z',
    '0',
    '9',
    '-',
    '_',
    '.',
    '*',
    '/',
    ':',
    '[',
    ']',
    '%',
    '@',
    ' ',
    '\n',
    '\t',
    '..',
    '*.',
    '::',
    'ffff',
    'é',
    '😀',
    '\x00',
    '\x7f',
  ];
  return Gen.list(minLen, maxLen, Gen.oneOf(pieces.map(Gen.constant).toList()))
      .map((parts) => parts.join());
}

/// Runs [fn] and returns 'ok:<kind>', 'err:<debug>', or 'threw:<error>'.
String outcomeOf(String Function() fn) {
  try {
    return 'ok:${fn()}';
  } on IdentityError catch (e) {
    return 'err:${e.debugName}';
  } catch (e) {
    return 'threw:$e';
  }
}

void main() {
  group('properties', () {
    test('ipv4 display round-trips random octets', () {
      check(
        'v4-round-trip',
        checkProperty<List<int>>(
          BigInt.from(5201),
          PbtOptions(numTests: 300, seed: BigInt.from(5201)),
          (rng) => Gen.list(4, 4, Gen.u8()).sample(rng),
          (octets) {
            final dotted = octets.join('.');
            final parsed = IpAddress.tryParse(dotted);
            return parsed is Ipv4Address &&
                '$parsed' == dotted &&
                parsed.octets.toList().toString() == octets.toString();
          },
        ),
      );
    });

    test('ipv6 display re-parses to the same address', () {
      check(
        'v6-display-fixpoint',
        checkProperty<List<int>>(
          BigInt.from(5202),
          PbtOptions(numTests: 300, seed: BigInt.from(5202)),
          (rng) => Gen.list(8, 8, smallInt(0, 0xffff)).sample(rng),
          (groups) {
            final full = groups.map((g) => g.toRadixString(16)).join(':');
            final first = IpAddress.tryParse(full);
            if (first is! Ipv6Address) {
              return false;
            }
            final display = '$first';
            if (display.contains(':::')) {
              return false;
            }
            return IpAddress.tryParse(display) == first;
          },
        ),
      );
    });

    test('v4-mapped addresses print dotted', () {
      check(
        'v6-mapped-dotted',
        checkProperty<List<int>>(
          BigInt.from(5203),
          PbtOptions(numTests: 200, seed: BigInt.from(5203)),
          (rng) => Gen.list(4, 4, Gen.u8()).sample(rng),
          (octets) {
            final text = '::ffff:${octets.join('.')}';
            return '${IpAddress.tryParse(text)}' == text;
          },
        ),
      );
    });

    test('generated valid names parse with and without root dot', () {
      check(
        'valid-names-accept',
        checkProperty<String>(
          BigInt.from(5204),
          PbtOptions(numTests: 300, seed: BigInt.from(5204)),
          (rng) => genDnsName().sample(rng),
          (name) {
            final plain = ReferenceIdentity.parse(name);
            final dotted = ReferenceIdentity.parse('$name.');
            return plain is DnsReferenceIdentity &&
                dotted is DnsReferenceIdentity &&
                plain == dotted;
          },
        ),
      );
    });

    test('wildcards match exactly one generated label', () {
      check(
        'wildcard-one-label',
        checkProperty<(String, String, String)>(
          BigInt.from(5205),
          PbtOptions(numTests: 300, seed: BigInt.from(5205)),
          (rng) => Gen.tuple3(genLabel(), genLabel(), genDnsName()).sample(rng),
          (input) {
            final (left, deep, suffix) = input;
            final presented = PresentedIdentities(['*.$suffix'], const []);
            final one = verifyServerIdentity(
                    ReferenceIdentity.parse('$left.$suffix'), presented)
                .kind;
            String two;
            try {
              verifyServerIdentity(
                  ReferenceIdentity.parse('$deep.$left.$suffix'), presented);
              two = 'matched';
            } on Mismatch {
              two = 'mismatch';
            }
            String bare;
            try {
              verifyServerIdentity(ReferenceIdentity.parse(suffix), presented);
              bare = 'matched';
            } on Mismatch {
              bare = 'mismatch';
            }
            return one == MatchKind.wildcardDns &&
                two == 'mismatch' &&
                bare == 'mismatch';
          },
        ),
      );
    });

    test('ascii case folding matches across cases', () {
      check(
        'case-fold',
        checkProperty<String>(
          BigInt.from(5206),
          PbtOptions(numTests: 300, seed: BigInt.from(5206)),
          (rng) => genDnsName().sample(rng),
          (name) {
            // Labels are ASCII by construction, so Dart's uppercase is the
            // ASCII fold on this input.
            final upper = name.toUpperCase();
            return verifyServerIdentity(ReferenceIdentity.parse(upper),
                    PresentedIdentities([name], const [])).kind ==
                MatchKind.exactDns;
          },
        ),
      );
    });

    test('hostile text fails closed with identity errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, List<String>)>(
          BigInt.from(5207),
          PbtOptions(numTests: 500, seed: BigInt.from(5207)),
          (rng) => (
            hostileIdentity(0, 40).sample(rng),
            Gen.list(0, 4, hostileIdentity(0, 30)).sample(rng),
          ),
          (input) {
            final outcome = outcomeOf(() {
              final ref = ReferenceIdentity.parse(input.$1);
              return verifyServerIdentity(
                  ref, PresentedIdentities(input.$2, const [])).kind.toString();
            });
            return outcome.startsWith('ok:') || outcome.startsWith('err:');
          },
        ),
      );
    });

    test('verification is deterministic over hostile text', () {
      check(
        'determinism',
        checkProperty<(String, List<String>)>(
          BigInt.from(5208),
          PbtOptions(numTests: 500, seed: BigInt.from(5208)),
          (rng) => (
            hostileIdentity(0, 40).sample(rng),
            Gen.list(0, 4, hostileIdentity(0, 30)).sample(rng),
          ),
          (input) {
            String run() => outcomeOf(() {
                  final ref = ReferenceIdentity.parse(input.$1);
                  final verified = verifyServerIdentity(
                      ref, PresentedIdentities(input.$2, const []));
                  return '${verified.kind}:${verified.debugName}';
                });
            return run() == run();
          },
        ),
      );
    });
  });
}
