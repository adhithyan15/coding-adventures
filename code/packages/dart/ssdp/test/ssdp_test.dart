/// Reference mirrors and edge census for `coding_adventures_ssdp`.
///
/// The `ref/` group transcribes the six Rust `#[test]`s one by one (same
/// fixtures, same mutations, same assertions). The remaining groups pin
/// the gate order, every byte limit, every header/USN/correlation/`max-age`
/// rule, all 19 error messages byte-for-byte, and the value semantics of
/// the request, response, and error types.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ssdp/ssdp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Mirrors the Rust test helper: the canonical response plus [extra].
List<int> response([String extra = '']) => utf8.encode(
      'HTTP/1.1 200 OK\r\n'
      'CACHE-CONTROL: max-age=1800\r\n'
      'EXT:\r\n'
      'LOCATION: http://192.168.1.10:1400/xml/device.xml\r\n'
      'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\n'
      'ST: upnp:rootdevice\r\n'
      'USN: uuid:device-123::upnp:rootdevice\r\n'
      '$extra\r\n',
    );

/// Throws unless [fn] raises the [SsdpError] equal to [want].
void expectError(void Function() fn, SsdpError want) {
  try {
    fn();
  } on SsdpError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    return;
  }
  throw StateError('expected $want, parsed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-canonical-m-search-request', (_) {
      expect(utf8.decode(encodeMSearch(const SearchRequest.defaults()))).toEqual(
          'M-SEARCH * HTTP/1.1\r\n'
          'HOST: 239.255.255.250:1900\r\n'
          'MAN: "ssdp:discover"\r\n'
          'MX: 2\r\n'
          'ST: ssdp:all\r\n'
          'USER-AGENT: coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1\r\n'
          '\r\n');
      return const Pass();
    })
    ..add('ref/request-rejects-injection-and-unbounded-wait', (_) {
      const injected = SearchRequest(
        searchTarget: 'ssdp:all\r\nX: injected',
        maximumWaitSeconds: 2,
        userAgent: 'coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1',
      );
      expectError(() => encodeMSearch(injected), const InvalidSearchTarget());
      const zeroMx = SearchRequest(
        searchTarget: 'ssdp:all',
        maximumWaitSeconds: 0,
        userAgent: 'coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1',
      );
      expectError(() => encodeMSearch(zeroMx), const InvalidMaximumWait(0));
      return const Pass();
    })
    ..add('ref/decodes-fields-and-optional-ids', (_) {
      final decoded = decodeSearchResponse(
        response('BOOTID.UPNP.ORG: 7\r\nCONFIGID.UPNP.ORG: 11\r\n'),
        'upnp:rootdevice',
      );
      expect(decoded.uniqueDeviceName).toEqual('uuid:device-123');
      expect(decoded.usnTarget).toEqual('upnp:rootdevice');
      expect(decoded.maxAgeSeconds).toEqual(1800);
      expect(decoded.bootId).toEqual(7);
      expect(decoded.configId).toEqual(11);
      return const Pass();
    })
    ..add('ref/ssdp-all-accepts-correlated-targets', (_) {
      final decoded = decodeSearchResponse(response(), 'ssdp:all');
      expect(decoded.searchTarget).toEqual('upnp:rootdevice');
      return const Pass();
    })
    ..add('ref/rejects-duplicates-bodies-and-mismatches', (_) {
      final duplicate = latin1.decode(response('ST: upnp:rootdevice\r\n'));
      expect(
        () => decodeSearchResponse(latin1.encode(duplicate), 'ssdp:all'),
      ).toThrow(DuplicateHeader);
      final withBody = [...response(), ...utf8.encode('body')];
      expectError(
        () => decodeSearchResponse(withBody, 'ssdp:all'),
        const MissingTerminator(),
      );
      expect(
        () => decodeSearchResponse(
          response(),
          'urn:schemas-upnp-org:device:MediaServer:1',
        ),
      ).toThrow(SearchTargetMismatch);
      return const Pass();
    })
    ..add('ref/rejects-bad-cache-and-usn-fields', (_) {
      final invalidCache = latin1.decode(response()).replaceFirst(
          'CACHE-CONTROL: max-age=1800', 'CACHE-CONTROL: max-age=0');
      expectError(
        () => decodeSearchResponse(latin1.encode(invalidCache), 'ssdp:all'),
        const InvalidCacheControl(),
      );
      final invalidUsn = latin1.decode(response()).replaceFirst(
            'uuid:device-123::upnp:rootdevice',
            'device-123::upnp:rootdevice',
          );
      expectError(
        () => decodeSearchResponse(latin1.encode(invalidUsn), 'ssdp:all'),
        const InvalidUsn(),
      );
      final uuidMismatch = latin1
          .decode(response())
          .replaceFirst('ST: upnp:rootdevice', 'ST: uuid:other-device')
          .replaceFirst('::upnp:rootdevice', '');
      expect(
        () => decodeSearchResponse(latin1.encode(uuidMismatch), 'ssdp:all'),
      ).toThrow(UsnTargetMismatch);
      return const Pass();
    })
    ..add('encode/mx-bounds-1-to-5', (_) {
      for (var mx = 1; mx <= 5; mx++) {
        final bytes = encodeMSearch(SearchRequest(
          searchTarget: 'ssdp:all',
          maximumWaitSeconds: mx,
          userAgent: 'u',
        ));
        expect(latin1.decode(bytes).contains('MX: $mx\r\n')).toBeTruthy();
      }
      for (final mx in [0, 6, 255, -1, 1000000]) {
        expectError(
          () => encodeMSearch(SearchRequest(
            searchTarget: 'ssdp:all',
            maximumWaitSeconds: mx,
            userAgent: 'u',
          )),
          InvalidMaximumWait(mx),
        );
      }
      return const Pass();
    })
    ..add('encode/target-allowlist-and-shape', (_) {
      for (final good in [
        'ssdp:all',
        'upnp:rootdevice',
        'uuid:x',
        'uuid:',
        'urn:x',
        'urn:',
        'urn:schemas-upnp-org:device:MediaServer:1',
        'u' * 251 + ':all', // not allowlisted, but shape-checked first
      ]) {
        try {
          encodeMSearch(SearchRequest(
            searchTarget: good,
            maximumWaitSeconds: 2,
            userAgent: 'u',
          ));
          expect(
            good == 'ssdp:all' ||
                good == 'upnp:rootdevice' ||
                good.startsWith('uuid:') ||
                good.startsWith('urn:'),
          ).toBeTruthy();
        } on InvalidSearchTarget {
          expect(
            good == 'ssdp:all' ||
                good == 'upnp:rootdevice' ||
                good.startsWith('uuid:') ||
                good.startsWith('urn:'),
          ).toBeFalsy();
        }
      }
      for (final bad in [
        '',
        'SSDP:ALL',
        'Upnp:Rootdevice',
        'http://x',
        'ssdp:all ',
        ' ssdp:all',
        'ssdp:all\t',
        'urn:x\x7f',
        'uuid:\u00e9',
        'x' * 257,
      ]) {
        expectError(
          () => encodeMSearch(SearchRequest(
            searchTarget: bad,
            maximumWaitSeconds: 2,
            userAgent: 'u',
          )),
          const InvalidSearchTarget(),
        );
      }
      // 256 bytes exactly is the ceiling.
      final edge = 'uuid:${'a' * 251}';
      expect(edge.length).toEqual(256);
      expect(
        utf8
            .decode(encodeMSearch(SearchRequest(
              searchTarget: edge,
              maximumWaitSeconds: 2,
              userAgent: 'u',
            )))
            .contains('ST: $edge\r\n'),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('encode/user-agent-shape-and-cap', (_) {
      for (final good in ['u', 'a b c', ' leading', 'trailing ']) {
        utf8.decode(encodeMSearch(SearchRequest(
          searchTarget: 'ssdp:all',
          maximumWaitSeconds: 2,
          userAgent: good,
        )));
      }
      expect(
        utf8
            .decode(encodeMSearch(SearchRequest(
              searchTarget: 'ssdp:all',
              maximumWaitSeconds: 2,
              userAgent: 'u' * 256,
            )))
            .contains('USER-AGENT: ${'u' * 256}\r\n'),
      ).toBeTruthy();
      for (final bad in [
        '',
        'u' * 257,
        'a\x00b',
        'a\nb',
        'a\rb',
        'x\ty', // only 0x20+ passes; C0 controls (incl. tab) are rejected
        'x\x7fy',
        'caf\u00e9',
      ]) {
        expectError(
          () => encodeMSearch(SearchRequest(
            searchTarget: 'ssdp:all',
            maximumWaitSeconds: 2,
            userAgent: bad,
          )),
          const InvalidRequestField('USER-AGENT'),
        );
      }
      return const Pass();
    })
    ..add('gates/requested-target-validated-first', (_) {
      // Invalid requested target beats every byte gate.
      expectError(
        () => decodeSearchResponse([0xff, 0xfe], 'not a target'),
        const InvalidSearchTarget(),
      );
      expectError(
        () => decodeSearchResponse([], ''),
        const InvalidSearchTarget(),
      );
      return const Pass();
    })
    ..add('gates/size-beats-encoding', (_) {
      // Over 8 KiB AND non-ASCII: the size gate fires first.
      final bytes = [...response(), ...List.filled(9000, 0xff)];
      expectError(
        () => decodeSearchResponse(bytes, 'ssdp:all'),
        DatagramTooLarge(actual: bytes.length, maximum: 8192),
      );
      return const Pass();
    })
    ..add('gates/size-boundary-8192-parses', (_) {
      // Exactly 8 KiB of valid shape parses; one byte more does not.
      // One padded line cannot do it (line cap 1024, LOCATION cap 2048),
      // so fill with fixed-width ignored headers plus one exact-fit line.
      // 57×138-byte lines + 1 fit line + 6 base = 64 headers: at the cap.
      List<int> sizedValid(int size) {
        var text = 'HTTP/1.1 200 OK\r\n'
            'CACHE-CONTROL: max-age=1800\r\n'
            'EXT:\r\n'
            'LOCATION: http://x/\r\n'
            'SERVER: s\r\n'
            'ST: upnp:rootdevice\r\n'
            'USN: uuid:dev-1::upnp:rootdevice\r\n';
        var n = 0;
        while (true) {
          // Room for the last line: the blank terminator costs 2 bytes on
          // top of the line's own CRLF (dart run disables asserts, so this
          // math is checked explicitly below, not asserted).
          final room = size - text.length - 4;
          if (room < 300) {
            final prefix = 'X-F${n.toString().padLeft(3, '0')}: ';
            text += '$prefix${'v' * (room - prefix.length)}\r\n\r\n';
            break;
          }
          text += 'X-F${n.toString().padLeft(3, '0')}: ${'v' * 128}\r\n';
          n++;
        }
        final out = latin1.encode(text);
        if (out.length != size) {
          throw StateError('sizedValid built ${out.length}, want $size');
        }
        return out;
      }

      expect(decodeSearchResponse(sizedValid(8192), 'ssdp:all').maxAgeSeconds)
          .toEqual(1800);
      expectError(
        () => decodeSearchResponse(sizedValid(8193), 'ssdp:all'),
        const DatagramTooLarge(actual: 8193, maximum: 8192),
      );
      return const Pass();
    })
    ..add('gates/encoding-beats-terminator', (_) {
      expectError(
        () => decodeSearchResponse([0x41, 0xff], 'ssdp:all'),
        const InvalidEncoding(),
      );
      expectError(
        () => decodeSearchResponse(
            utf8.encode('HTTP/1.1 200 OK\r\n\r\n\u00e9'), 'ssdp:all'),
        const InvalidEncoding(),
      );
      return const Pass();
    })
    ..add('gates/terminator-beats-body', (_) {
      for (final tail in ['', '\n\n', 'X', '!\r\n', 'A']) {
        expectError(
          () => decodeSearchResponse(
            latin1.encode('HTTP/1.1 200 OK\r\nH: v\r\n$tail'),
            'ssdp:all',
          ),
          const MissingTerminator(),
        );
      }
      return const Pass();
    })
    ..add('gates/body-beats-status', (_) {
      // Blank line mid-datagram AND a bad status: body wins.
      expectError(
        () => decodeSearchResponse(
          latin1.encode('BOGUS\r\nH: v\r\n\r\nBODY\r\n\r\n'),
          'ssdp:all',
        ),
        const UnexpectedBody(),
      );
      expectError(
        () => decodeSearchResponse(
          [
            ...response().sublist(0, response().length - 4),
            ...latin1.encode('\r\n\r\nEXTRA: 1\r\n\r\n')
          ],
          'ssdp:all',
        ),
        const UnexpectedBody(),
      );
      return const Pass();
    })
    ..add('gates/status-is-exact', (_) {
      for (final status in [
        'HTTP/1.0 200 OK',
        'HTTP/1.1 200 ok',
        'HTTP/1.1 200 OK ',
        ' HTTP/1.1 200 OK',
        '',
        'http/1.1 200 ok',
      ]) {
        expectError(
          () => decodeSearchResponse(
            latin1.encode(
                '$status\r\n${latin1.decode(response()).split('\r\n').skip(1).join('\r\n')}'),
            'ssdp:all',
          ),
          const InvalidStatusLine(),
        );
      }
      return const Pass();
    })
    ..add('headers/count-and-length-bounds', (_) {
      String withFillers(int count, [int valueLen = 1]) {
        final fillers = List.generate(
          count,
          (n) => 'X-F$n: ${'v' * valueLen}',
        ).join('\r\n');
        return latin1.decode(response('$fillers\r\n'));
      }

      // 6 base + 58 = 64 parses; one more trips the count gate.
      expect(
        decodeSearchResponse(
          latin1.encode(withFillers(58)),
          'ssdp:all',
        ).maxAgeSeconds,
      ).toEqual(1800);
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withFillers(59)),
          'ssdp:all',
        ),
        const TooManyHeaders(),
      );
      // A 1024-byte line parses; 1025 does not.
      String withLongLine(int lineLen) {
        final value = 'v' * (lineLen - 'X-Long: '.length);
        return latin1.decode(response('X-Long: $value\r\n'));
      }

      expect(
        decodeSearchResponse(
          latin1.encode(withLongLine(1024)),
          'ssdp:all',
        ).maxAgeSeconds,
      ).toEqual(1800);
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withLongLine(1025)),
          'ssdp:all',
        ),
        const HeaderLineTooLong(),
      );
      return const Pass();
    })
    ..add('headers/line-shapes', (_) {
      // Each mutant line replaces the SERVER line.
      void check(String line) {
        final text = latin1.decode(response()).replaceFirst(
              'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\n',
              '$line\r\n',
            );
        expectError(
          () => decodeSearchResponse(latin1.encode(text), 'ssdp:all'),
          const InvalidHeaderLine(),
        );
      }

      check(' SERVER: v'); // leading space
      check('\tSERVER: v'); // leading tab
      check('SERVER without colon'); // no colon
      check(': value-only'); // empty name
      check('SERV ER: v'); // space in name
      check('SERV@ER: v'); // @ is not a token byte
      check('SERVER\x7f: v'); // DEL in name
      // Lone CR inside a line survives the CRLF split, then trips the value.
      final loneCr = latin1.decode(response()).replaceFirst(
            'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\n',
            'SERVER: a\rb\r\n',
          );
      expectError(
        () => decodeSearchResponse(latin1.encode(loneCr), 'ssdp:all'),
        const InvalidHeaderLine(),
      );
      // Token bytes all parse: exercise every symbol in one name.
      final symbols = '!#\$%&\'*+-.^_`|~';
      final tokenOk = latin1.decode(response()).replaceFirst(
            'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\n',
            'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\nX$symbols: v\r\n',
          );
      expect(decodeSearchResponse(latin1.encode(tokenOk), 'ssdp:all').server)
          .toEqual('TestOS/1.0 UPnP/2.0 Test/1.0');
      return const Pass();
    })
    ..add('headers/duplicates-report-lowercased-name', (_) {
      final sameCase = latin1.decode(response('ST: upnp:rootdevice\r\n'));
      expectError(
        () => decodeSearchResponse(latin1.encode(sameCase), 'ssdp:all'),
        const DuplicateHeader('st'),
      );
      // Cross-case duplicates collide after lowercasing.
      final crossCase = latin1.decode(response('sT: upnp:rootdevice\r\n'));
      expectError(
        () => decodeSearchResponse(latin1.encode(crossCase), 'ssdp:all'),
        const DuplicateHeader('st'),
      );
      // Unknown headers collide too.
      final unknownDup = latin1.decode(response('X-Dup: 1\r\nX-DUP: 2\r\n'));
      expectError(
        () => decodeSearchResponse(latin1.encode(unknownDup), 'ssdp:all'),
        const DuplicateHeader('x-dup'),
      );
      return const Pass();
    })
    ..add('headers/unknown-ignored-case-and-space-tolerant', (_) {
      // Unknown lines, any case, extra spaces around values: all fine.
      final text = latin1.decode(response(
        'X-Unknown-1: anything at all!\r\n'
        'x-unknown-2:more\r\n'
        'CACHE-CONTROL-EXTRA: max-age=5\r\n',
      ));
      final decoded = decodeSearchResponse(latin1.encode(text), 'ssdp:all');
      expect(decoded.maxAgeSeconds).toEqual(1800);
      // Names match case-insensitively; values trim ASCII whitespace.
      final folded = 'HTTP/1.1 200 OK\r\n'
          'cache-control:   max-age=60\t\r\n'
          'ext:  \t\r\n'
          'Location:  http://x/  \r\n'
          'server:\tTestOS\r\n'
          'St: upnp:rootdevice\r\n'
          'usn: uuid:dev-1::upnp:rootdevice\r\n'
          '\r\n';
      final foldedDecoded =
          decodeSearchResponse(latin1.encode(folded), 'ssdp:all');
      expect(foldedDecoded.maxAgeSeconds).toEqual(60);
      expect(foldedDecoded.location).toEqual('http://x/');
      expect(foldedDecoded.server).toEqual('TestOS');
      return const Pass();
    })
    ..add('required/every-header-is-required', (_) {
      const required = [
        ('CACHE-CONTROL', 'cache-control'),
        ('EXT', 'ext'),
        ('LOCATION', 'location'),
        ('SERVER', 'server'),
        ('ST', 'st'),
        ('USN', 'usn'),
      ];
      final lines = latin1.decode(response()).split('\r\n');
      for (final (prefix, name) in required) {
        final dropped = lines.where((l) => !l.startsWith(prefix)).join('\r\n');
        expect(dropped.length < latin1.decode(response()).length).toBeTruthy();
        expectError(
          () => decodeSearchResponse(latin1.encode(dropped), 'ssdp:all'),
          MissingHeader(name),
        );
      }
      // Empty-after-trim values count as missing (except EXT, see below).
      for (final (prefix, name) in required.where((r) => r.$2 != 'ext')) {
        final emptied = latin1.decode(response()).replaceFirst(
              RegExp('^$prefix:.*\$', multiLine: true),
              '$prefix:   ',
            );
        expectError(
          () => decodeSearchResponse(latin1.encode(emptied), 'ssdp:all'),
          MissingHeader(name),
        );
      }
      return const Pass();
    })
    ..add('required/ext-present-but-must-be-empty', (_) {
      for (final value in ['x', '0', '.', 'null']) {
        final text = latin1.decode(response()).replaceFirst(
              'EXT:\r\n',
              'EXT: $value\r\n',
            );
        expectError(
          () => decodeSearchResponse(latin1.encode(text), 'ssdp:all'),
          const InvalidExt(),
        );
      }
      // Whitespace-only trims to empty: accepted.
      final blank = latin1.decode(response()).replaceFirst(
            'EXT:\r\n',
            'EXT:  \t \r\n',
          );
      expect(decodeSearchResponse(latin1.encode(blank), 'ssdp:all').location)
          .toEqual('http://192.168.1.10:1400/xml/device.xml');
      return const Pass();
    })
    ..add('target/response-validated-and-correlated', (_) {
      // Response ST must itself be a valid target.
      final badSt = latin1.decode(response()).replaceFirst(
            'ST: upnp:rootdevice',
            'ST: bogus target',
          );
      expectError(
        () => decodeSearchResponse(latin1.encode(badSt), 'ssdp:all'),
        const InvalidSearchTarget(),
      );
      // Exact request/response match, and ssdp:all wildcard.
      expect(
        decodeSearchResponse(response(), 'upnp:rootdevice').searchTarget,
      ).toEqual('upnp:rootdevice');
      // Mismatch reports requested-vs-actual exactly.
      expectError(
        () => decodeSearchResponse(response(), 'urn:schemas-x:1'),
        const SearchTargetMismatch(
          expected: 'urn:schemas-x:1',
          actual: 'upnp:rootdevice',
        ),
      );
      return const Pass();
    })
    ..add('usn/shapes-and-caps', (_) {
      String withUsn(String usn) => latin1.decode(response()).replaceFirst(
            'USN: uuid:device-123::upnp:rootdevice',
            'USN: $usn',
          );
      // USN over 512 bytes is rejected before parsing.
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withUsn('uuid:${'a' * 600}')),
          'ssdp:all',
        ),
        const InvalidUsn(),
      );
      for (final bad in [
        'device-123::upnp:rootdevice', // no uuid: prefix
        'UUID:device-123', // prefix is case-sensitive
        'uuid:', // empty identifier
        'uuid:${'a' * 129}', // identifier over 128
        'uuid:has space::upnp:rootdevice',
        'uuid:has!bang',
        'uuid:dev-1::', // empty target
        'uuid:dev-1::a::b', // nested separator in target
      ]) {
        expectError(
          () => decodeSearchResponse(
            latin1.encode(withUsn(bad)),
            'ssdp:all',
          ),
          const InvalidUsn(),
        );
      }
      // Identifier at exactly 128 with every legal symbol parses.
      final ident = 'Aa0-._:${'b' * 121}';
      expect(ident.length).toEqual(128);
      final decoded = decodeSearchResponse(
        latin1.encode(withUsn('uuid:$ident::upnp:rootdevice')),
        'ssdp:all',
      );
      expect(decoded.uniqueDeviceName).toEqual('uuid:${ident.toLowerCase()}');
      expect(decoded.usnTarget).toEqual('upnp:rootdevice');
      // UDN lowercases; the USN target keeps its case.
      final mixedSt = latin1.decode(response()).replaceFirst(
            'ST: upnp:rootdevice',
            'ST: urn:UPNP:ROOTDEVICE',
          );
      final mixed = decodeSearchResponse(
        latin1.encode(mixedSt.replaceFirst(
          'USN: uuid:device-123::upnp:rootdevice',
          'USN: uuid:DEV-9::urn:UPNP:ROOTDEVICE',
        )),
        'ssdp:all',
      );
      expect(mixed.uniqueDeviceName).toEqual('uuid:dev-9');
      expect(mixed.usnTarget).toEqual('urn:UPNP:ROOTDEVICE');
      return const Pass();
    })
    ..add('usn/correlation-branches', (_) {
      String withStUsn(String st, String usn) {
        var text = latin1
            .decode(response())
            .replaceFirst('ST: upnp:rootdevice', 'ST: $st')
            .replaceFirst('USN: uuid:device-123::upnp:rootdevice', 'USN: $usn');
        return text;
      }

      // uuid ST + bare matching UDN, matched case-insensitively.
      for (final request in ['ssdp:all', 'uuid:dev-9']) {
        final decoded = decodeSearchResponse(
          latin1.encode(withStUsn('uuid:dev-9', 'uuid:DEV-9')),
          request,
        );
        expect(decoded.usnTarget).toBeNull();
        expect(decoded.uniqueDeviceName).toEqual('uuid:dev-9');
      }
      // uuid ST + target present: mismatch even when the UDN matches.
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withStUsn('uuid:dev-9', 'uuid:dev-9::upnp:rootdevice')),
          'ssdp:all',
        ),
        const UsnTargetMismatch(
          expected: 'uuid:dev-9',
          actual: 'upnp:rootdevice',
        ),
      );
      // uuid ST + non-matching UDN: mismatch with null actual.
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withStUsn('uuid:dev-9', 'uuid:other')),
          'ssdp:all',
        ),
        const UsnTargetMismatch(expected: 'uuid:dev-9', actual: null),
      );
      // Non-uuid ST requires an exactly equal target (case-sensitive).
      expectError(
        () => decodeSearchResponse(
          latin1.encode(
              withStUsn('upnp:rootdevice', 'uuid:dev-1::UPNP:ROOTDEVICE')),
          'ssdp:all',
        ),
        const UsnTargetMismatch(
          expected: 'upnp:rootdevice',
          actual: 'UPNP:ROOTDEVICE',
        ),
      );
      // Bare UDN against a non-uuid ST: null actual mismatches.
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withStUsn('upnp:rootdevice', 'uuid:dev-1')),
          'ssdp:all',
        ),
        const UsnTargetMismatch(
          expected: 'upnp:rootdevice',
          actual: null,
        ),
      );
      // Request/response correlation is case-SENSITIVE (unlike the UDN
      // comparison): a valid-but-cased request never matches.
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withStUsn('uuid:dev-9', 'uuid:dev-9')),
          'uuid:DEV-9',
        ),
        const SearchTargetMismatch(
          expected: 'uuid:DEV-9',
          actual: 'uuid:dev-9',
        ),
      );
      return const Pass();
    })
    ..add('usn/mismatch-display-mirrors-rust-debug', (_) {
      const none = UsnTargetMismatch(expected: 'upnp:rootdevice', actual: null);
      expect(none.toString()).toEqual(
        'SSDP USN target None does not match response target `upnp:rootdevice`',
      );
      const some = UsnTargetMismatch(expected: 'urn:x', actual: 'plain');
      expect(some.toString()).toEqual(
        'SSDP USN target Some("plain") does not match response target `urn:x`',
      );
      // Short escapes plus minimal-lowercase \u{h} for the rest of C0 + DEL.
      const evil = UsnTargetMismatch(
        expected: 'e',
        actual: 'a"b\\c\nd\re\tf\x00g\x07h\x7f',
      );
      expect(evil.toString()).toEqual(
        'SSDP USN target Some("a\\"b\\\\c\\nd\\re\\tf\\0g\\u{7}h\\u{7f}") '
        'does not match response target `e`',
      );
      return const Pass();
    })
    ..add('max-age/directives-and-range', (_) {
      String withAge(String age) => latin1.decode(response()).replaceFirst(
            'CACHE-CONTROL: max-age=1800',
            'CACHE-CONTROL: $age',
          );
      for (final good in [
        'max-age=1',
        'max-age=604800',
        'max-age=007',
        'no-cache, max-age=60',
        'max-age=60, other',
        ' max-age=3600 ',
      ]) {
        final decoded = decodeSearchResponse(
          latin1.encode(withAge(good)),
          'ssdp:all',
        );
        expect(decoded.maxAgeSeconds > 0).toBeTruthy();
      }
      expect(
        decodeSearchResponse(
          latin1.encode(withAge('max-age=007')),
          'ssdp:all',
        ).maxAgeSeconds,
      ).toEqual(7);
      for (final bad in [
        'max-age=0',
        'max-age=604801',
        'max-age=',
        'max-age=x',
        'max-age=1,max-age=2',
        'max-age=1, max-age=2',
        'no-cache',
        'MAX-AGE=5',
        'max-age=+5',
        'max-age=4294967296',
        'max-age=99999999999999999999999',
      ]) {
        expectError(
          () => decodeSearchResponse(
            latin1.encode(withAge(bad)),
            'ssdp:all',
          ),
          const InvalidCacheControl(),
        );
      }
      return const Pass();
    })
    ..add('ids/boot-and-config-optional-u32', (_) {
      String withIds(String extra) => latin1.decode(response(extra));
      final decoded = decodeSearchResponse(
        latin1
            .encode(withIds('BOOTID.UPNP.ORG: 7\r\nCONFIGID.UPNP.ORG: 11\r\n')),
        'ssdp:all',
      );
      expect(decoded.bootId).toEqual(7);
      expect(decoded.configId).toEqual(11);
      // Absent stays null; zero and u32-max are legal.
      final bare = decodeSearchResponse(response(), 'ssdp:all');
      expect(bare.bootId).toBeNull();
      expect(bare.configId).toBeNull();
      final edges = decodeSearchResponse(
        latin1.encode(withIds(
          'BOOTID.UPNP.ORG: 0\r\nCONFIGID.UPNP.ORG: 4294967295\r\n',
        )),
        'ssdp:all',
      );
      expect(edges.bootId).toEqual(0);
      expect(edges.configId).toEqual(4294967295);
      for (final bad in [
        '',
        'x',
        '-1',
        '+5',
        '4294967296',
        '99999999999999999999999'
      ]) {
        for (final name in ['BOOTID.UPNP.ORG', 'CONFIGID.UPNP.ORG']) {
          expectError(
            () => decodeSearchResponse(
              latin1.encode(withIds('$name: $bad\r\n')),
              'ssdp:all',
            ),
            InvalidUnsignedHeader(name.toLowerCase()),
          );
        }
      }
      return const Pass();
    })
    ..add('caps/location-and-server-lengths', (_) {
      String withServer(String server) =>
          latin1.decode(response()).replaceFirst(
                'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0',
                'SERVER: $server',
              );
      // SERVER cap is 512: exact passes, one more fails field-named.
      expect(
        decodeSearchResponse(
          latin1.encode(withServer('s' * 512)),
          'ssdp:all',
        ).server,
      ).toEqual('s' * 512);
      expectError(
        () => decodeSearchResponse(
          latin1.encode(withServer('s' * 513)),
          'ssdp:all',
        ),
        const InvalidRequestField('SERVER'),
      );
      // The 2048 LOCATION cap is unreachable through decode: any value
      // over 1024 trips the line gate first (same in Rust). Pin that.
      final longLocation = latin1.decode(response()).replaceFirst(
            'LOCATION: http://192.168.1.10:1400/xml/device.xml',
            'LOCATION: http://${'h' * 2000}/',
          );
      expectError(
        () => decodeSearchResponse(latin1.encode(longLocation), 'ssdp:all'),
        const HeaderLineTooLong(),
      );
      return const Pass();
    })
    ..add('values/all-19-messages-are-byte-exact', (_) {
      const cases = [
        (
          InvalidRequestField('USER-AGENT'),
          'InvalidRequestField',
          'invalid SSDP USER-AGENT'
        ),
        (
          InvalidSearchTarget(),
          'InvalidSearchTarget',
          'invalid SSDP search target'
        ),
        (
          InvalidMaximumWait(0),
          'InvalidMaximumWait',
          'SSDP MX must be between 1 and 5, got 0'
        ),
        (
          DatagramTooLarge(actual: 9000, maximum: 8192),
          'DatagramTooLarge',
          'SSDP datagram is 9000 bytes, exceeding the 8192-byte limit'
        ),
        (InvalidEncoding(), 'InvalidEncoding', 'SSDP datagram must be ASCII'),
        (
          MissingTerminator(),
          'MissingTerminator',
          'SSDP datagram must end with one empty header line'
        ),
        (
          UnexpectedBody(),
          'UnexpectedBody',
          'SSDP search response must not have a body'
        ),
        (
          InvalidStatusLine(),
          'InvalidStatusLine',
          'SSDP search response must be HTTP/1.1 200 OK'
        ),
        (
          TooManyHeaders(),
          'TooManyHeaders',
          'SSDP response exceeds the 64-header limit'
        ),
        (
          HeaderLineTooLong(),
          'HeaderLineTooLong',
          'SSDP header exceeds the 1024-byte limit'
        ),
        (InvalidHeaderLine(), 'InvalidHeaderLine', 'invalid SSDP header line'),
        (
          DuplicateHeader('st'),
          'DuplicateHeader',
          'duplicate SSDP header `st`'
        ),
        (MissingHeader('usn'), 'MissingHeader', 'SSDP response is missing usn'),
        (InvalidExt(), 'InvalidExt', 'SSDP EXT header must be empty'),
        (
          InvalidCacheControl(),
          'InvalidCacheControl',
          'invalid SSDP CACHE-CONTROL max-age'
        ),
        (
          InvalidUnsignedHeader('bootid.upnp.org'),
          'InvalidUnsignedHeader',
          'invalid SSDP bootid.upnp.org unsigned integer'
        ),
        (InvalidUsn(), 'InvalidUsn', 'invalid SSDP USN/UDN'),
        (
          SearchTargetMismatch(expected: 'a', actual: 'b'),
          'SearchTargetMismatch',
          'SSDP response target `b` does not match requested `a`'
        ),
        (
          UsnTargetMismatch(expected: 'a', actual: null),
          'UsnTargetMismatch',
          'SSDP USN target None does not match response target `a`'
        ),
      ];
      expect(cases.length).toEqual(19);
      for (final (error, name, message) in cases) {
        expect(error.debugName).toEqual(name);
        expect(error.toString()).toEqual(message);
      }
      return const Pass();
    })
    ..add('values/equality-hash-and-request-defaults', (_) {
      expect(
        const SearchRequest.defaults() ==
            const SearchRequest(
              searchTarget: 'ssdp:all',
              maximumWaitSeconds: 2,
              userAgent: 'coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1',
            ),
      ).toBeTruthy();
      expect(
        const SearchRequest.defaults().hashCode ==
            const SearchRequest(
              searchTarget: 'ssdp:all',
              maximumWaitSeconds: 2,
              userAgent: 'coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1',
            ).hashCode,
      ).toBeTruthy();
      expect(
        const SearchRequest.defaults() ==
            const SearchRequest(
              searchTarget: 'ssdp:all',
              maximumWaitSeconds: 3,
              userAgent: 'u',
            ),
      ).toBeFalsy();
      expect(const SearchRequest.defaults().toString())
          .toEqual('SearchRequest(ssdp:all, mx=2)');
      // Error equality across every payload carrier.
      expect(const InvalidRequestField('a') == const InvalidRequestField('a'))
          .toBeTruthy();
      expect(const InvalidRequestField('a') == const InvalidRequestField('b'))
          .toBeFalsy();
      expect(const InvalidMaximumWait(1) == const InvalidMaximumWait(2))
          .toBeFalsy();
      expect(
        const DatagramTooLarge(actual: 1, maximum: 2) ==
            const DatagramTooLarge(actual: 1, maximum: 3),
      ).toBeFalsy();
      expect(const DuplicateHeader('a') == const DuplicateHeader('a'))
          .toBeTruthy();
      expect(const DuplicateHeader('a') == const MissingHeader('a'))
          .toBeFalsy();
      expect(
        const UsnTargetMismatch(expected: 'a', actual: 'b') ==
            const UsnTargetMismatch(expected: 'a', actual: 'b'),
      ).toBeTruthy();
      expect(
        const UsnTargetMismatch(expected: 'a', actual: 'b') ==
            const UsnTargetMismatch(expected: 'a', actual: null),
      ).toBeFalsy();
      expect(const InvalidUsn() == const InvalidExt()).toBeFalsy();
      expect(const InvalidUsn() == 'invalid SSDP USN/UDN').toBeFalsy();
      return const Pass();
    })
    ..add('values/response-value-semantics', (_) {
      final first = decodeSearchResponse(response(), 'ssdp:all');
      final second = decodeSearchResponse(response(), 'ssdp:all');
      expect(first == second).toBeTruthy();
      expect(first.hashCode == second.hashCode).toBeTruthy();
      expect(first.toString()).toEqual(
        'SearchResponse(upnp:rootdevice @ http://192.168.1.10:1400/xml/device.xml)',
      );
      // Inequality witnesses across the fields.
      final otherTarget = latin1
          .decode(response())
          .replaceFirst(
            'ST: upnp:rootdevice',
            'ST: urn:x',
          )
          .replaceFirst(
            'USN: uuid:device-123::upnp:rootdevice',
            'USN: uuid:device-123::urn:x',
          );
      expect(
        first == decodeSearchResponse(latin1.encode(otherTarget), 'ssdp:all'),
      ).toBeFalsy();
      final otherAge = latin1.decode(response()).replaceFirst(
            'max-age=1800',
            'max-age=60',
          );
      expect(
        first == decodeSearchResponse(latin1.encode(otherAge), 'ssdp:all'),
      ).toBeFalsy();
      expect(first == 'not a response').toBeFalsy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
