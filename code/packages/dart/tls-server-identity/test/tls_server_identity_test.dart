import 'package:coding_adventures_tls_server_identity/tls_server_identity.dart';
import 'package:test/test.dart';

MatchKind verifyDns(String reference, List<String> names) =>
    verifyServerIdentity(ReferenceIdentity.parse(reference),
        PresentedIdentities(names, const [])).kind;

IdentityError verifyDnsErr(String reference, List<String> names) {
  try {
    verifyDns(reference, names);
  } on IdentityError catch (e) {
    return e;
  }
  fail('expected IdentityError for $reference vs $names');
}

IdentityError parseErr(String input) {
  try {
    ReferenceIdentity.parse(input);
  } on IdentityError catch (e) {
    return e;
  }
  fail('expected IdentityError for $input');
}

void main() {
  group('reference behaviour (mirrors the Rust suite)', () {
    test('exact dns matching is ascii case insensitive', () {
      expect(verifyDns('api.example.test', ['API.Example.TEST']),
          MatchKind.exactDns);
    });

    test('one trailing root dot is presentation only', () {
      expect(verifyDns('api.example.test.', ['API.EXAMPLE.TEST.']),
          MatchKind.exactDns);
    });

    test('wildcard matches exactly one leftmost label', () {
      expect(verifyDns('mail.example.test', ['*.example.test']),
          MatchKind.wildcardDns);
      expect(verifyDnsErr('deep.mail.example.test', ['*.example.test']),
          isA<Mismatch>());
      expect(verifyDnsErr('example.test', ['*.example.test']), isA<Mismatch>());
    });

    test('malformed wildcards are ignored while a valid san can match', () {
      expect(
          verifyDns('api.example.test', [
            'api.*.test',
            'a*pi.example.test',
            '*.*.example.test',
            'api.example.test',
          ]),
          MatchKind.exactDns);
    });

    test('invalid presented names are counted without echoing them', () {
      final error = verifyDnsErr('api.example.test', ['bad_name', 'two..dots']);
      expect(error, const Mismatch(invalidDnsIdentifiers: 2));
      expect('$error', isNot(contains('bad_name')));
      expect('$error', isNot(contains('two..dots')));
    });

    test('reference wildcards are never allowed', () {
      expect(parseErr('*.example.test'),
          const InvalidReference(InvalidDnsName.wildcardNotAllowed));
    });

    test('invalid reference syntax fails closed', () {
      final cases = <String, InvalidDnsName>{
        '': InvalidDnsName.empty,
        '.': InvalidDnsName.empty,
        'two..dots': InvalidDnsName.emptyLabel,
        '-api.example': InvalidDnsName.leadingHyphen,
        'api-.example': InvalidDnsName.trailingHyphen,
        'api_example': InvalidDnsName.invalidCharacter,
        'https://example.test': InvalidDnsName.invalidCharacter,
        'example.test:443': InvalidDnsName.invalidCharacter,
        '[2001:db8::1]': InvalidDnsName.invalidCharacter,
        'exämple.test': InvalidDnsName.nonAscii,
      };
      cases.forEach((input, reason) {
        expect(parseErr(input), InvalidReference(reason), reason: input);
      });
    });

    test('dns length limits are enforced', () {
      final longLabel = '${'a' * (maxDnsLabelLen + 1)}.test';
      expect(parseErr(longLabel),
          const InvalidReference(InvalidDnsName.labelTooLong));

      final longName = List.filled(128, 'a').join('.');
      expect(longName.length, greaterThan(maxDnsNameLen));
      expect(
          parseErr(longName), const InvalidReference(InvalidDnsName.tooLong));
    });

    test('ascii a-labels are compared without claiming idna conversion', () {
      expect(verifyDns('xn--bcher-kva.example', ['XN--BCHER-KVA.EXAMPLE']),
          MatchKind.exactDns);
    });

    test('ipv4 matches only typed ip san', () {
      final reference = ReferenceIdentity.parse('192.0.2.10');
      final mismatch = PresentedIdentities(
          ['192.0.2.10'], [IpAddress.tryParse('192.0.2.11')!]);
      expect(() => verifyServerIdentity(reference, mismatch),
          throwsA(isA<Mismatch>()));

      final match =
          PresentedIdentities(const [], [IpAddress.tryParse('192.0.2.10')!]);
      expect(verifyServerIdentity(reference, match).kind, MatchKind.ipAddress);
    });

    test('ipv6 matches canonical octets not textual spelling', () {
      final reference = ReferenceIdentity.parse('2001:db8::1');
      final matching = PresentedIdentities(
          const [], [IpAddress.tryParse('2001:0db8:0:0:0:0:0:1')!]);
      expect(
          verifyServerIdentity(reference, matching).kind, MatchKind.ipAddress);
    });

    test('dns reference never cross matches an ip san', () {
      final reference = ReferenceIdentity.parse('api.example.test');
      final presented =
          PresentedIdentities(const [], [IpAddress.tryParse('192.0.2.10')!]);
      expect(() => verifyServerIdentity(reference, presented),
          throwsA(isA<Mismatch>()));
    });

    test('collection limit fails before a match is considered', () {
      final reference = ReferenceIdentity.parse('api.example.test');
      final names =
          List.filled(maxPresentedIdentifiers + 1, 'api.example.test');
      expect(
          () => verifyServerIdentity(
              reference, PresentedIdentities(names, const [])),
          throwsA(const TooManyPresentedIdentifiers(
              maximum: maxPresentedIdentifiers,
              actual: maxPresentedIdentifiers + 1)));
    });

    test('empty presented collection is a closed mismatch', () {
      expect(verifyDnsErr('api.example.test', const []),
          const Mismatch(invalidDnsIdentifiers: 0));
    });

    test('debug output redacts reference values', () {
      final dns = ReferenceIdentity.parse('secret-host.example.test');
      final ip = ReferenceIdentity.parse('192.0.2.44');
      expect('$dns', isNot(contains('secret-host')));
      expect('$ip', isNot(contains('192.0.2.44')));
    });
  });

  group('ip parsing (probe-verified Rust grammar)', () {
    test('dotted quads are strict', () {
      expect(IpAddress.tryParse('1.2.3.4'), isA<Ipv4Address>());
      for (final bad in [
        '01.2.3.4', // no leading zeros
        '1.2.3', // too few parts
        '1.2.3.4.5', // too many parts
        '1.2.3.256', // octet out of range
        '1.2.3.4 ', // no trailing space
        ' 1.2.3.4', // no leading space
        'a.b.c.d', // no alpha octets
        '', // empty
      ]) {
        expect(IpAddress.tryParse(bad), isNull, reason: bad);
      }
    });

    test('ipv6 compression follows the single-compressor rules', () {
      expect(IpAddress.tryParse('::'), isA<Ipv6Address>());
      expect(IpAddress.tryParse('::1'), isA<Ipv6Address>());
      expect(IpAddress.tryParse('1::'), isA<Ipv6Address>());
      expect(IpAddress.tryParse('FE80::1'), isA<Ipv6Address>());
      for (final bad in [
        ':::', // bare triple colon
        '1::2::3', // two compressors
        ':::::', // only colons
        '1:2:3:4:5:6:7', // too few groups without compression
        '1:2:3:4:5:6:7:8:9', // too many groups
        '12345::', // group out of range
        '1::2::', // compressor plus trailing double colon
        'fe80::1%eth0', // no zone ids
      ]) {
        expect(IpAddress.tryParse(bad), isNull, reason: bad);
      }
    });

    test('embedded ipv4 is final-piece only', () {
      expect(IpAddress.tryParse('::ffff:1.2.3.4'), isA<Ipv6Address>());
      expect(IpAddress.tryParse('1.2.3.4'), isA<Ipv4Address>());
      for (final bad in [
        '1.2.3.4::', // v4 must be last
        '::1.2.3.4::', // v4 must be last
        '::ffff:01.2.3.4', // strict quads also when embedded
      ]) {
        expect(IpAddress.tryParse(bad), isNull, reason: bad);
      }
    });

    test('ipv4 display is the dotted quad', () {
      expect('${IpAddress.tryParse('192.0.2.10')}', '192.0.2.10');
    });

    test('ipv6 display compresses the longest zero run', () {
      expect('${IpAddress.tryParse('0:0:0:0:0:0:0:0')}', '::');
      expect('${IpAddress.tryParse('0:0:0:0:0:0:0:1')}', '::1');
      // First run wins ties; a lone zero group never compresses.
      expect('${IpAddress.tryParse('1:0:0:2:0:0:0:3')}', '1:0:0:2::3');
      expect('${IpAddress.tryParse('1:0:2:3:4:5:6:7')}', '1:0:2:3:4:5:6:7');
      expect('${IpAddress.tryParse('1:2:3:4:5:6:7:8')}', '1:2:3:4:5:6:7:8');
      // Hex prints lowercase without padding.
      expect('${IpAddress.tryParse('2001:0DB8::1')}', '2001:db8::1');
    });

    test('ipv6 display prints v4-mapped addresses dotted', () {
      expect('${IpAddress.tryParse('::ffff:1.2.3.4')}', '::ffff:1.2.3.4');
      expect(
          "${IpAddress.tryParse('0:0:0:0:0:ffff:1.2.3.4')}", '::ffff:1.2.3.4');
    });

    test('addresses compare by variant plus octets', () {
      final v4a = IpAddress.tryParse('1.2.3.4')!;
      final v4b = IpAddress.tryParse('1.2.3.4')!;
      final v4c = IpAddress.tryParse('1.2.3.5')!;
      final v6 = IpAddress.tryParse('::ffff:1.2.3.4')!;
      expect(v4a, v4b);
      expect(v4a.hashCode, v4b.hashCode);
      expect(v4a == v4c, isFalse);
      // Same tail octets, different variant: never equal.
      expect(v4a == v6, isFalse);
    });

    test('octet buffers are snapshots', () {
      final v4 = IpAddress.tryParse('1.2.3.4')! as Ipv4Address;
      v4.octets[0] = 9;
      expect(v4.octets[0], 1);
      final v6 = IpAddress.tryParse('::1')! as Ipv6Address;
      v6.octets[15] = 9;
      expect(v6.octets[15], 1);
    });
  });

  group('debug escaping (Rust str-Debug over the verified table)', () {
    String presentedDebug(List<String> names) =>
        PresentedIdentities(names, const []).debugName;

    test('named escapes match Rust', () {
      expect(presentedDebug(['a\nb\tc\rd\\e\x00f']),
          'PresentedIdentities { dns_names: ["a\\nb\\tc\\rd\\\\e\\0f"], ip_addresses: [] }');
      expect(presentedDebug(['"quoted"']),
          'PresentedIdentities { dns_names: ["\\"quoted\\""], ip_addresses: [] }');
    });

    test('apostrophe stays bare like Rust str-Debug', () {
      expect(presentedDebug(["it's"]),
          'PresentedIdentities { dns_names: ["it\'s"], ip_addresses: [] }');
    });

    test('range boundaries escape exactly like the probe', () {
      // 0x1F escapes, 0x20 is bare; 0x7E is bare, 0x7F escapes.
      expect(presentedDebug(['\x1f \x7e\x7f']),
          r'PresentedIdentities { dns_names: ["\u{1f} ~\u{7f}"], ip_addresses: [] }');
      // NBSP and soft hyphen escape; é and 😀 stay bare.
      expect(presentedDebug(['\u00a0\u00adé😀']),
          'PresentedIdentities { dns_names: ["\\u{a0}\\u{ad}é😀"], ip_addresses: [] }');
      // Combining mark escapes; the last scalar escapes too.
      expect(presentedDebug(['\u0301']),
          r'PresentedIdentities { dns_names: ["\u{301}"], ip_addresses: [] }');
      expect(presentedDebug([String.fromCharCode(0x10FFFF)]),
          r'PresentedIdentities { dns_names: ["\u{10ffff}"], ip_addresses: [] }');
    });

    test('lone surrogates render in the same numeric form', () {
      expect(presentedDebug([String.fromCharCode(0xD800)]),
          r'PresentedIdentities { dns_names: ["\u{d800}"], ip_addresses: [] }');
    });
  });

  group('snapshots and error spellings', () {
    test('presented collections are snapshots', () {
      final dns = ['a.example'];
      final ips = [IpAddress.tryParse('1.2.3.4')!];
      final presented = PresentedIdentities(dns, ips);
      dns.add('evil.example');
      ips.clear();
      expect(presented.dnsNames, ['a.example']);
      expect(presented.ipAddresses.length, 1);

      presented.dnsNames.add('evil.example');
      presented.ipAddresses.clear();
      expect(presented.dnsNames, ['a.example']);
      expect(presented.ipAddresses.length, 1);
    });

    test('error display and debug spellings match the reference', () {
      expect('${const InvalidReference(InvalidDnsName.empty)}',
          'invalid reference server identity: Empty');
      expect(const InvalidReference(InvalidDnsName.empty).debugName,
          'InvalidReference(Empty)');
      expect('${const TooManyPresentedIdentifiers(maximum: 8, actual: 9)}',
          'presented identity count 9 exceeds maximum 8');
      expect(const TooManyPresentedIdentifiers(maximum: 8, actual: 9).debugName,
          'TooManyPresentedIdentifiers { maximum: 8, actual: 9 }');
      expect('${const Mismatch(invalidDnsIdentifiers: 2)}',
          'server identity mismatch (2 invalid DNS identifiers ignored)');
      expect(const Mismatch(invalidDnsIdentifiers: 2).debugName,
          'Mismatch { invalid_dns_identifiers: 2 }');
    });

    test('identities compare by value', () {
      final a = ReferenceIdentity.parse('Example.COM');
      final b = ReferenceIdentity.parse('Example.COM');
      final c = ReferenceIdentity.parse('other.com');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == c, isFalse);
      expect(a == ReferenceIdentity.parse('1.2.3.4'), isFalse);
    });

    test('ip references compare by address', () {
      final a = ReferenceIdentity.parse('192.0.2.10');
      final b = ReferenceIdentity.parse('192.0.2.10');
      final c = ReferenceIdentity.parse('192.0.2.11');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == c, isFalse);
      expect(a == ReferenceIdentity.parse('example.com'), isFalse);
    });

    test('address flags and spellings', () {
      final v4 = IpAddress.tryParse('192.0.2.10')!;
      final v6 = IpAddress.tryParse('2001:db8::1')!;
      expect(v4.isV4, isTrue);
      expect(v4.isV6, isFalse);
      expect(v6.isV4, isFalse);
      expect(v6.isV6, isTrue);
      expect(v4.debugName, '192.0.2.10');
      expect(v6.debugName, '2001:db8::1');
      expect(v6, IpAddress.tryParse('2001:0db8:0:0:0:0:0:1'));
      expect(v6.hashCode, IpAddress.tryParse('2001:0db8:0:0:0:0:0:1').hashCode);
      expect(v6 == v4, isFalse);
    });

    test('constructors reject bad octet buffers', () {
      expect(() => Ipv4Address([1, 2, 3]), throwsRangeError);
      expect(() => Ipv4Address([1, 2, 3, 256]), throwsRangeError);
      expect(() => Ipv6Address(List.filled(15, 0)), throwsRangeError);
      expect(() => Ipv6Address([...List.filled(15, 0), 256]), throwsRangeError);
    });

    test('trailing compression prints the bare head', () {
      expect('${IpAddress.tryParse('1::')}', '1::');
      expect('${IpAddress.tryParse('1:2::')}', '1:2::');
    });

    test('verified identities and match kinds spell out', () {
      final verified = verifyServerIdentity(
          ReferenceIdentity.parse('a.example'),
          PresentedIdentities(['a.example'], const []));
      expect(verified.debugName, 'VerifiedServerIdentity { kind: ExactDns }');
      expect('$verified', verified.debugName);
      expect(
          verified,
          verifyServerIdentity(ReferenceIdentity.parse('b.example'),
              PresentedIdentities(['b.example'], const [])));
      expect(verified.hashCode, MatchKind.exactDns.hashCode);
      expect('${MatchKind.wildcardDns}', 'WildcardDns');
      expect('${MatchKind.ipAddress}', 'IpAddress');
    });

    test('presented identities stringify like their debug form', () {
      final presented =
          PresentedIdentities(['a.example'], [IpAddress.tryParse('::1')!]);
      expect('$presented', presented.debugName);
      expect(presented.debugName,
          'PresentedIdentities { dns_names: ["a.example"], ip_addresses: [::1] }');
    });

    test('dns names spell and hash by value', () {
      final name =
          (ReferenceIdentity.parse('Example.COM') as DnsReferenceIdentity).name;
      expect(name.debugName, 'DnsName(length: 11, labels: 2)');
      expect('$name', name.debugName);
      expect(
          name,
          (ReferenceIdentity.parse('Example.COM') as DnsReferenceIdentity)
              .name);
      expect(
          name ==
              (ReferenceIdentity.parse('other.com') as DnsReferenceIdentity)
                  .name,
          isFalse);
    });

    test('reasons and errors spell and hash by value', () {
      expect('${InvalidDnsName.invalidWildcard}', 'InvalidWildcard');
      expect(const InvalidReference(InvalidDnsName.empty).hashCode,
          const InvalidReference(InvalidDnsName.empty).hashCode);
      expect(
          const InvalidReference(InvalidDnsName.empty) ==
              const InvalidReference(InvalidDnsName.tooLong),
          isFalse);
      expect(const TooManyPresentedIdentifiers(maximum: 8, actual: 9).hashCode,
          const TooManyPresentedIdentifiers(maximum: 8, actual: 9).hashCode);
      expect(
          const TooManyPresentedIdentifiers(maximum: 8, actual: 9) ==
              const TooManyPresentedIdentifiers(maximum: 8, actual: 10),
          isFalse);
      expect(const Mismatch(invalidDnsIdentifiers: 1).hashCode,
          const Mismatch(invalidDnsIdentifiers: 1).hashCode);
      expect(
          const Mismatch(invalidDnsIdentifiers: 1) ==
              const Mismatch(invalidDnsIdentifiers: 2),
          isFalse);
      expect(
          const Mismatch(invalidDnsIdentifiers: 1) ==
              const TooManyPresentedIdentifiers(maximum: 8, actual: 9),
          isFalse);
    });
  });
}
