/// Seeded properties for `coding_adventures_dsmr_p1`, on the in-lane `pbt`
/// engine: CRC zero-input invariance, valid-frame round-trips over generated
/// field values, checksum-tamper detection, fail-closed truncation, limit
/// monotonicity, duplicate injection, and unit-swap rejection.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_dsmr_p1/dsmr_p1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> frame(String body) {
  final bytes = <int>[...utf8.encode(body), 0x21];
  final sum = crc16(bytes).toRadixString(16).toUpperCase().padLeft(4, '0');
  return [...bytes, ...utf8.encode(sum), 0x0d, 0x0a];
}

/// Builds a minimal valid body from generated parts.
String buildBody({
  required String importKw,
  required String tariff,
  required bool gas,
  required List<String> phases,
}) {
  final lines = [
    '1-3:0.2.8(50)',
    '0-0:1.0.0(101209113020W)',
    '0-0:96.1.1(4B384547303034303436333935353037)',
    '1-0:1.8.1(1.5*kWh)',
    '1-0:1.8.2(2.5*kWh)',
    '1-0:2.8.1(3.5*kWh)',
    '1-0:2.8.2(4.5*kWh)',
    '0-0:96.14.0($tariff)',
    '1-0:1.7.0($importKw)',
    '1-0:2.7.0(0.0*kW)',
    ...phases,
    if (gas) '0-1:24.2.1(101209112500W)(7.25*m3)',
  ];
  return '/ISK5\\2MT382-1000\r\n\r\n${lines.join('\r\n')}\r\n';
}

String decimal(BigInt mills) =>
    '${mills ~/ BigInt.from(1000)}.${(mills % BigInt.from(1000)).toInt().toString().padLeft(3, '0')}';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/crc16-zero-input-stays-zero', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(16)),
        (len) => crc16(List.filled(len.toInt(), 0)) == 0,
        PbtOptions(numTests: 100, seed: BigInt.from(20801)),
      );
      return const Pass();
    })
    ..add('props/valid-frames-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(999999999)),
        Gen.oneOf([Gen.constant('0001'), Gen.constant('0002')]),
        Gen.boolean(),
      );
      assertProperty(
        gen,
        (t) {
          final kw = '${decimal(t.$1)}*kW';
          final telegram = parseTelegram(
            frame(buildBody(importKw: kw, tariff: t.$2, gas: t.$3, phases: [])),
          );
          return telegram.electricityImportKw == double.parse(decimal(t.$1)) &&
              telegram.activeTariff == t.$2 &&
              (telegram.gas != null) == t.$3;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20802)),
      );
      return const Pass();
    })
    ..add('props/checksum-tamper-always-detected', (_) {
      final valid = frame(buildBody(
        importKw: '1.000*kW',
        tariff: '0002',
        gas: true,
        phases: [],
      ));
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(3)),
        (pos) {
          final tampered = List<int>.from(valid);
          final bang = tampered.lastIndexOf(0x21);
          final at = bang + 1 + pos.toInt();
          tampered[at] = tampered[at] == 0x30 ? 0x31 : 0x30;
          try {
            parseTelegram(tampered);
            return false;
          } on ChecksumMismatch {
            return true;
          } on DsmrP1Error {
            return false; // wrong gate: the shape is intact
          }
        },
        PbtOptions(numTests: 100, seed: BigInt.from(20803)),
      );
      return const Pass();
    })
    ..add('props/truncation-fails-closed', (_) {
      final valid = frame(buildBody(
        importKw: '1.000*kW',
        tariff: '0002',
        gas: true,
        phases: [],
      ));
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(valid.length)),
        (cut) {
          try {
            parseTelegram(valid.sublist(0, cut.toInt()));
            return cut.toInt() == valid.length; // only the whole frame parses
          } on DsmrP1Error {
            return cut.toInt() != valid.length;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20804)),
      );
      return const Pass();
    })
    ..add('props/random-bytes-only-raise-dsmr-errors', (_) {
      assertProperty(
        Gen.bytes(0, 200),
        (bytes) {
          try {
            parseTelegram(bytes);
            return true;
          } on DsmrP1Error {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 2000, seed: BigInt.from(20805)),
      );
      return const Pass();
    })
    ..add('props/limit-monotonicity', (_) {
      final valid = frame(buildBody(
        importKw: '1.000*kW',
        tariff: '0002',
        gas: false,
        phases: ['1-0:32.7.0(230.0*V)'],
      ));
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(valid.length + 8)),
        (limit) {
          final max = limit.toInt();
          try {
            final telegram = parseTelegramWithLimit(valid, max);
            return max >= valid.length &&
                telegram == parseTelegramWithLimit(valid, max + 1);
          } on TooLarge catch (e) {
            return e.limit == max && max < valid.length;
          } on DsmrP1Error {
            return false; // a valid frame only ever trips the size gate
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20806)),
      );
      return const Pass();
    })
    ..add('props/duplicating-any-required-line-dup-errors', (_) {
      const lines = [
        '1-3:0.2.8(50)',
        '0-0:1.0.0(101209113020W)',
        '1-0:1.8.1(1.5*kWh)',
        '1-0:1.7.0(1.000*kW)',
        '0-0:96.14.0(0002)',
      ];
      const fields = [
        'version',
        'timestamp',
        'import_tariff_1',
        'import_power',
        'active_tariff',
      ];
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(lines.length - 1)),
        (pick) {
          final i = pick.toInt();
          final body = buildBody(
            importKw: '1.000*kW',
            tariff: '0002',
            gas: false,
            phases: [],
          ).replaceFirst('${lines[i]}\r\n', '${lines[i]}\r\n${lines[i]}\r\n');
          try {
            parseTelegram(frame(body));
            return false;
          } on DuplicateField catch (e) {
            return e.field == fields[i];
          } on DsmrP1Error {
            return false;
          }
        },
        PbtOptions(numTests: 100, seed: BigInt.from(20807)),
      );
      return const Pass();
    })
    ..add('props/unit-swap-always-wrong-unit', (_) {
      const units = ['V', 'A', 'kW', 'kWh', 'm3', 'W', 'MWh', ''];
      assertProperty(
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(2)),
          Gen.integer(BigInt.zero, BigInt.from(units.length - 1)),
        ),
        (t) {
          const victims = [
            ('1-0:1.8.1(1.5*kWh)', '1.5', 'import_tariff_1', 'kWh'),
            ('1-0:1.7.0(1.000*kW)', '1.000', 'import_power', 'kW'),
            ('1-0:32.7.0(230.0*V)', '230.0', 'voltage_l1', 'V'),
          ];
          final (line, number, field, expected) = victims[t.$1.toInt()];
          final unit = units[t.$2.toInt()];
          final body = buildBody(
            importKw: '1.000*kW',
            tariff: '0002',
            gas: false,
            phases: ['1-0:32.7.0(230.0*V)'],
          ).replaceFirst(line, '${line.split('(')[0]}($number*$unit)');
          try {
            parseTelegram(frame(body));
            return unit == expected;
          } on WrongUnit catch (e) {
            return e.field == field && e.unit == unit && unit != expected;
          } on DsmrP1Error {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(20808)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
