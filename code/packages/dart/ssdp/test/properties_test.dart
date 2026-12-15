/// Seeded properties for `coding_adventures_ssdp`, on the in-lane `pbt`
/// engine: canonical encode shape, valid-response round-trips, truncation
/// and random-byte fail-closed behavior, MX/target echo, duplicate
/// injection, `max-age` range modeling, and UDN lowercasing.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_ssdp/ssdp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> response(List<String> headers) =>
    latin1.encode('HTTP/1.1 200 OK\r\n${headers.join('\r\n')}\r\n\r\n');

List<String> baseHeaders({
  String st = 'upnp:rootdevice',
  String usn = 'uuid:device-123::upnp:rootdevice',
  String age = 'max-age=1800',
}) =>
    [
      'CACHE-CONTROL: $age',
      'EXT:',
      'LOCATION: http://192.168.1.10:1400/xml/device.xml',
      'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0',
      'ST: $st',
      'USN: $usn',
    ];

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/encode-is-canonical', (_) {
      final gen = Gen.tuple3(
        Gen.oneOf([
          Gen.constant('ssdp:all'),
          Gen.constant('upnp:rootdevice'),
          Gen.constant('uuid:dev-1'),
          Gen.constant('urn:x'),
        ]),
        Gen.integer(BigInt.one, BigInt.from(5)),
        Gen.oneOf([
          Gen.constant('u'),
          Gen.constant('Test/1.0'),
          Gen.constant('a b'),
        ]),
      );
      assertProperty(
        gen,
        (t) {
          final text = latin1.decode(encodeMSearch(SearchRequest(
            searchTarget: t.$1,
            maximumWaitSeconds: t.$2.toInt(),
            userAgent: t.$3,
          )));
          return text ==
              'M-SEARCH * HTTP/1.1\r\n'
                  'HOST: 239.255.255.250:1900\r\n'
                  'MAN: "ssdp:discover"\r\n'
                  'MX: ${t.$2}\r\n'
                  'ST: ${t.$1}\r\n'
                  'USER-AGENT: ${t.$3}\r\n'
                  '\r\n';
        },
        PbtOptions(numTests: 200, seed: BigInt.from(20901)),
      );
      return const Pass();
    })
    ..add('props/valid-responses-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.one, BigInt.from(604800)),
        Gen.boolean(),
        Gen.boolean(),
      );
      assertProperty(
        gen,
        (t) {
          final headers = baseHeaders(age: 'max-age=${t.$1}');
          if (t.$2) headers.add('BOOTID.UPNP.ORG: 42');
          if (t.$3) {
            headers.add('CONFIGID.UPNP.ORG: 7');
          }
          final decoded = decodeSearchResponse(response(headers), 'ssdp:all');
          return decoded.maxAgeSeconds == t.$1.toInt() &&
              (decoded.bootId == 42) == t.$2 &&
              (decoded.configId == 7) == t.$3 &&
              decoded.uniqueDeviceName == 'uuid:device-123' &&
              decoded.usnTarget == 'upnp:rootdevice';
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20902)),
      );
      return const Pass();
    })
    ..add('props/truncation-fails-closed', (_) {
      final valid = response(baseHeaders());
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(valid.length)),
        (cut) {
          try {
            decodeSearchResponse(valid.sublist(0, cut.toInt()), 'ssdp:all');
            return cut.toInt() == valid.length;
          } on SsdpError {
            return cut.toInt() != valid.length;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20903)),
      );
      return const Pass();
    })
    ..add('props/random-bytes-only-raise-ssdp-errors', (_) {
      final gen = Gen.tuple2(
        Gen.bytes(0, 300),
        Gen.oneOf([
          Gen.constant('ssdp:all'),
          Gen.constant('upnp:rootdevice'),
          Gen.constant('not a target'),
          Gen.constant(''),
        ]),
      );
      assertProperty(
        gen,
        (t) {
          try {
            decodeSearchResponse(t.$1, t.$2);
            return true;
          } on SsdpError {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 2000, seed: BigInt.from(20904)),
      );
      return const Pass();
    })
    ..add('props/random-strings-only-raise-ssdp-errors-on-encode', (_) {
      final gen = Gen.tuple3(
        Gen.bytes(0, 40),
        Gen.integer(BigInt.from(-2), BigInt.from(7)),
        Gen.bytes(0, 40),
      );
      assertProperty(
        gen,
        (t) {
          try {
            encodeMSearch(SearchRequest(
              searchTarget: latin1.decode(t.$1),
              maximumWaitSeconds: t.$2.toInt(),
              userAgent: latin1.decode(t.$3),
            ));
            return true;
          } on SsdpError {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 2000, seed: BigInt.from(20905)),
      );
      return const Pass();
    })
    ..add('props/duplicating-any-header-dup-errors', (_) {
      final base = baseHeaders();
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(base.length - 1)),
        (pick) {
          final i = pick.toInt();
          final headers = List<String>.from(base)..add(base[i]);
          try {
            decodeSearchResponse(response(headers), 'ssdp:all');
            return false;
          } on DuplicateHeader catch (e) {
            return e.name == base[i].split(':')[0].toLowerCase();
          } on SsdpError {
            return false;
          }
        },
        PbtOptions(numTests: 100, seed: BigInt.from(20906)),
      );
      return const Pass();
    })
    ..add('props/max-age-models-range-1-to-604800', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(700000)),
        (v) {
          final n = v.toInt();
          try {
            final decoded = decodeSearchResponse(
              response(baseHeaders(age: 'max-age=$n')),
              'ssdp:all',
            );
            return n >= 1 && n <= 604800 && decoded.maxAgeSeconds == n;
          } on InvalidCacheControl {
            return n < 1 || n > 604800;
          } on SsdpError {
            return false;
          }
        },
        PbtOptions(numTests: 500, seed: BigInt.from(20907)),
      );
      return const Pass();
    })
    ..add('props/udn-always-decodes-lowercase', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(999999)),
        (v) {
          final id = 'DEV-${v.toRadixString(16).toUpperCase()}';
          final decoded = decodeSearchResponse(
            response(baseHeaders(
              st: 'uuid:${id.toLowerCase()}',
              usn: 'uuid:$id',
            )),
            'ssdp:all',
          );
          return decoded.uniqueDeviceName == 'uuid:${id.toLowerCase()}';
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20908)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
